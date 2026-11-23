//! The Claude backend: one long-lived `claude -p` process per session, spoken to over `stream-json` (ADR 0009, 0018).
//!
//! What a session needs of it, and how it is met:
//! - `send`, `interrupt` and `answer_approval` write a line to the process; one thread owns its stdin, so a write that
//!   is stuck (a process that stopped reading) blocks only its caller, and `stop` still ends the process.
//! - `stop` ends the program and everything it started (`ProcessTree`: a job object on Windows, which also ends them
//!   if the app itself dies; a process group on Unix, which does not), without waiting for any other call.
//! - what the process prints is read by one thread that frames it, and one that turns it into `BackendEvent`s:
//!   text batched (`batch`), a turn's end by the CLI's own `result` line, a failure when the process ends unasked.
//! - the CLI is given an environment built here, never the app's own (`launch::scrub_environment`).

use std::collections::HashMap;
use std::io::{Read, Write};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::batch::TextBatcher;
use super::launch::{arguments, scrub_environment, session_uuid, ClaudeOptions, Mode};
use super::stream::{classify, clip, Frame, Incoming, LineFramer, MAX_LINE_BYTES};
use crate::process_tree::ProcessTree;
use crate::supervisor::backend::{BackendEvent, BackendFactory, BackendSink, SessionBackend, StartSpec};

/// The name a session gives to ask for this backend.
pub const BACKEND_NAME: &str = "claude";

/// How long a request that is not a user turn (an interrupt, an answer) waits for its line to be taken by the process.
const CONTROL_WAIT: Duration = Duration::from_secs(5);
/// How long the CLI has to say whether a session can be resumed.
const PROBE_TIMEOUT: Duration = Duration::from_secs(30);
/// How long a process that has closed its output has to end before it is ended.
const EXIT_GRACE: Duration = Duration::from_secs(5);
/// How much of the end of stderr is kept to say why a process failed.
const STDERR_TAIL: usize = 4096;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub struct ClaudeFactory {
    options: ClaudeOptions,
}

impl ClaudeFactory {
    pub fn new(options: ClaudeOptions) -> ClaudeFactory {
        ClaudeFactory { options }
    }
}

impl BackendFactory for ClaudeFactory {
    fn start(&self, spec: &StartSpec, sink: BackendSink) -> Result<Arc<dyn SessionBackend>, String> {
        if spec.backend != BACKEND_NAME {
            return Err(format!("this factory starts the {BACKEND_NAME:?} backend, not {:?}", spec.backend));
        }
        if !std::path::Path::new(&spec.cwd).is_dir() {
            return Err(format!("the folder {:?} does not exist", spec.cwd));
        }
        let environment = scrub_environment(std::env::vars_os());
        if !environment.removed.is_empty() {
            log::debug!("the Claude backend leaves out {} variables of the app's environment: {}", environment.removed.len(), environment.removed.join(", "));
        }
        let uuid = session_uuid(&spec.session_id);
        // A session that was started and never given a turn has no history for the CLI to resume, and the CLI says so by
        // failing: ask it first, with nothing to read, and start as a new session when it has none.
        let mode = if spec.resume {
            match self.session_exists(&uuid, &spec.cwd, &environment.kept)? {
                true => Mode::Resume,
                false => Mode::New,
            }
        } else {
            Mode::New
        };
        let mut command = self.command(&uuid, mode, &spec.cwd, &environment.kept);
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        ProcessTree::prepare(&mut command);
        let mut child = command.spawn().map_err(|e| self.spawn_error(&e))?;
        let tree = ProcessTree::adopt(&child);
        let stdin = child.stdin.take().ok_or("the process has no input")?;
        let stdout = child.stdout.take().ok_or("the process has no output")?;
        let stderr = child.stderr.take().ok_or("the process has no error output")?;

        let (writes, jobs) = mpsc::channel::<WriteJob>();
        let shared = Arc::new(Shared {
            stopping: AtomicBool::new(false),
            tree: Mutex::new(Some(tree)),
            writer: Mutex::new(Some(writes)),
            approvals: Mutex::new(HashMap::new()),
            next_request: AtomicU64::new(1),
        });
        let (to_pump, from_reader) = mpsc::channel::<Msg>();
        let tail = Arc::new(Mutex::new(Vec::<u8>::new()));
        let tail_done = Arc::new(AtomicBool::new(false));

        spawn_thread("claude-stdin", move || write_loop(stdin, jobs))?;
        spawn_thread("claude-stdout", move || read_loop(stdout, to_pump))?;
        {
            let (tail, done) = (tail.clone(), tail_done.clone());
            spawn_thread("claude-stderr", move || keep_tail(stderr, tail, done))?;
        }
        {
            let shared = shared.clone();
            spawn_thread("claude-events", move || pump(from_reader, child, shared, sink, tail, tail_done))?;
        }
        Ok(Arc::new(ClaudeBackend { shared }))
    }
}

impl ClaudeFactory {
    fn command(&self, uuid: &str, mode: Mode, cwd: &str, env: &[(std::ffi::OsString, std::ffi::OsString)]) -> Command {
        let mut command = Command::new(&self.options.program);
        command.args(arguments(&self.options, uuid, mode)).current_dir(cwd).env_clear();
        command.envs(env.iter().map(|(k, v)| (k, v)));
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // a program of the app must not open a console window of its own
            command.creation_flags(0x0800_0000);
        }
        command
    }

    fn spawn_error(&self, e: &std::io::Error) -> String {
        if e.kind() == std::io::ErrorKind::NotFound {
            format!("could not start {:?}: it was not found (is Claude Code installed, and is it on the PATH?)", self.options.program.display().to_string())
        } else {
            format!("could not start {:?}: {e}", self.options.program.display().to_string())
        }
    }

    /// Whether the CLI has a session to resume under this id, by the CLI's own answer: started to resume it with nothing
    /// to read, it ends at once, successfully if the session is there and with "No conversation found" if not.
    fn session_exists(&self, uuid: &str, cwd: &str, env: &[(std::ffi::OsString, std::ffi::OsString)]) -> Result<bool, String> {
        let mut command = self.command(uuid, Mode::Resume, cwd, env);
        command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        ProcessTree::prepare(&mut command);
        let mut child = command.spawn().map_err(|e| self.spawn_error(&e))?;
        let tree = ProcessTree::adopt(&child);
        let out = child.stdout.take().map(|mut s| std::thread::spawn(move || read_capped(&mut s)));
        let err = child.stderr.take().map(|mut s| std::thread::spawn(move || read_capped(&mut s)));
        let deadline = Instant::now() + PROBE_TIMEOUT;
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
                Ok(None) => {
                    tree.kill();
                    let _ = child.wait();
                    return Err(format!("the CLI did not say within {} seconds whether session {uuid} can be resumed", PROBE_TIMEOUT.as_secs()));
                }
                Err(e) => return Err(format!("could not wait for the CLI: {e}")),
            }
        };
        let said = [out, err].into_iter().flatten().filter_map(|h| h.join().ok()).collect::<Vec<_>>().join(" ");
        if status.success() {
            Ok(true)
        } else if said.contains("No conversation found") {
            Ok(false)
        } else {
            Err(format!("the CLI could not resume session {uuid} ({}){}", describe_exit(&status), if said.trim().is_empty() { String::new() } else { format!(": {}", clip(said.trim(), 500)) }))
        }
    }
}

fn read_capped(stream: &mut impl Read) -> String {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    while let Ok(n) = stream.read(&mut chunk) {
        if n == 0 {
            break;
        }
        if buf.len() < 64 * 1024 {
            buf.extend_from_slice(&chunk[..n]);
        }
    }
    String::from_utf8_lossy(&buf).into_owned()
}

fn spawn_thread(name: &str, body: impl FnOnce() + Send + 'static) -> Result<(), String> {
    std::thread::Builder::new().name(name.to_string()).spawn(body).map(|_| ()).map_err(|e| format!("could not start a thread for the backend: {e}"))
}

fn describe_exit(status: &ExitStatus) -> String {
    match status.code() {
        Some(code) => format!("exit code {code}"),
        None => "ended by a signal".to_string(),
    }
}

// ---- the running backend ------------------------------------------------------------------------------------------

struct WriteJob {
    line: String,
    done: Option<Sender<Result<(), String>>>,
}

struct Shared {
    /// Set when this host ended the process (a stop, or a failure it has reported): its end is then not a failure.
    stopping: AtomicBool,
    /// The process tree, until the process has been reaped: after that its id may belong to another process.
    tree: Mutex<Option<ProcessTree>>,
    writer: Mutex<Option<Sender<WriteJob>>>,
    /// The tool requests the CLI waits on, by id, with the input to hand back when one is allowed.
    approvals: Mutex<HashMap<String, Value>>,
    next_request: AtomicU64,
}

impl Shared {
    fn kill(&self) {
        if let Some(tree) = lock(&self.tree).as_ref() {
            tree.kill();
        }
    }

    /// Queues a line for the process and waits (up to `wait`, or for as long as it takes) until it has been written.
    fn write(&self, line: String, wait: Option<Duration>) -> Result<(), String> {
        let ended = || "the session's process has ended".to_string();
        let writer = lock(&self.writer).clone().ok_or_else(ended)?;
        let (done, written) = mpsc::channel();
        writer.send(WriteJob { line, done: Some(done) }).map_err(|_| ended())?;
        match wait {
            None => written.recv().map_err(|_| ended())?,
            Some(limit) => match written.recv_timeout(limit) {
                Ok(result) => result,
                Err(RecvTimeoutError::Timeout) => Err("the process is not taking its input: end the session".to_string()),
                Err(RecvTimeoutError::Disconnected) => Err(ended()),
            },
        }
    }

    /// Queues a line and does not wait for it.
    fn write_later(&self, line: String) {
        if let Some(writer) = lock(&self.writer).as_ref() {
            let _ = writer.send(WriteJob { line, done: None });
        }
    }
}

pub struct ClaudeBackend {
    shared: Arc<Shared>,
}

impl SessionBackend for ClaudeBackend {
    fn send(&self, text: &str) -> Result<(), String> {
        let line = json!({"type": "user", "message": {"role": "user", "content": text}}).to_string();
        self.shared.write(line, None)
    }

    fn answer_approval(&self, request_id: &str, allow: bool) -> Result<(), String> {
        let input = lock(&self.shared.approvals).remove(request_id).ok_or_else(|| format!("no request {request_id:?} is waiting: it was answered already, or the turn ended"))?;
        let answer = if allow {
            json!({"behavior": "allow", "updatedInput": input})
        } else {
            json!({"behavior": "deny", "message": "The owner did not allow this."})
        };
        let line = json!({"type": "control_response", "response": {"subtype": "success", "request_id": request_id, "response": answer}}).to_string();
        self.shared.write(line, Some(CONTROL_WAIT))
    }

    fn interrupt(&self) -> Result<(), String> {
        let id = format!("dc-interrupt-{}", self.shared.next_request.fetch_add(1, Ordering::SeqCst));
        let line = json!({"type": "control_request", "request_id": id, "request": {"subtype": "interrupt"}}).to_string();
        self.shared.write(line, Some(CONTROL_WAIT))
    }

    fn stop(&self) {
        self.shared.stopping.store(true, Ordering::SeqCst);
        self.shared.kill();
        // no more writes; the writer thread ends and closes the process's input
        lock(&self.shared.writer).take();
    }
}

impl Drop for ClaudeBackend {
    fn drop(&mut self) {
        self.stop();
    }
}

// ---- the threads --------------------------------------------------------------------------------------------------

fn write_loop(mut stdin: std::process::ChildStdin, jobs: mpsc::Receiver<WriteJob>) {
    let mut broken: Option<String> = None;
    while let Ok(job) = jobs.recv() {
        let result = match &broken {
            Some(why) => Err(why.clone()),
            None => {
                let mut bytes = job.line.into_bytes();
                bytes.push(b'\n');
                match stdin.write_all(&bytes).and_then(|_| stdin.flush()) {
                    Ok(()) => Ok(()),
                    Err(e) => {
                        let why = format!("the process did not take its input: {e}");
                        broken = Some(why.clone());
                        Err(why)
                    }
                }
            }
        };
        if let Some(done) = job.done {
            let _ = done.send(result);
        }
    }
}

enum Msg {
    Out(Vec<u8>),
    Closed,
}

fn read_loop(mut stdout: std::process::ChildStdout, to_pump: Sender<Msg>) {
    let mut chunk = vec![0u8; 64 * 1024];
    loop {
        match stdout.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                if to_pump.send(Msg::Out(chunk[..n].to_vec())).is_err() {
                    return;
                }
            }
        }
    }
    let _ = to_pump.send(Msg::Closed);
}

fn keep_tail(mut stderr: std::process::ChildStderr, tail: Arc<Mutex<Vec<u8>>>, done: Arc<AtomicBool>) {
    let mut chunk = [0u8; 4096];
    while let Ok(n) = stderr.read(&mut chunk) {
        if n == 0 {
            break;
        }
        let mut tail = lock(&tail);
        tail.extend_from_slice(&chunk[..n]);
        if tail.len() > STDERR_TAIL {
            let cut = tail.len() - STDERR_TAIL;
            tail.drain(..cut);
        }
    }
    done.store(true, Ordering::SeqCst);
}

struct Pump {
    shared: Arc<Shared>,
    sink: BackendSink,
    batcher: TextBatcher,
    /// Set once a failure has been reported: the end of the process that follows is not a second one.
    reported: bool,
}

impl Pump {
    fn say(&self, event: BackendEvent) {
        if !self.shared.stopping.load(Ordering::SeqCst) {
            (self.sink)(event);
        }
    }

    /// What is held of the reply goes out before anything else is said, so the order is the order it happened in.
    fn flush_text(&mut self) {
        if let Some(text) = self.batcher.take(Instant::now()) {
            self.say(BackendEvent::Text(text));
        }
    }

    fn fail(&mut self, reason: String) {
        self.flush_text();
        self.reported = true;
        self.say(BackendEvent::Failed(reason));
        // the supervisor stops a failed backend; if it does not, the process still must not run on unobserved
        self.shared.stopping.store(true, Ordering::SeqCst);
        self.shared.kill();
    }

    fn frame(&mut self, frame: Frame) {
        match frame {
            Frame::TooLong { bytes } => self.fail(format!("the CLI printed a line of {bytes} bytes, over the {MAX_LINE_BYTES} a session accepts")),
            Frame::Line(line) => self.incoming(classify(&line)),
        }
    }

    fn incoming(&mut self, incoming: Incoming) {
        match incoming {
            Incoming::Text(text) => {
                if let Some(text) = self.batcher.push(&text, Instant::now()) {
                    self.say(BackendEvent::Text(text));
                }
            }
            Incoming::Result { ok, reason } => {
                self.flush_text();
                lock(&self.shared.approvals).clear();
                self.say(BackendEvent::TurnEnded { ok, reason });
            }
            Incoming::PermissionRequest { request_id, tool, input } => {
                self.flush_text();
                lock(&self.shared.approvals).insert(request_id.clone(), input);
                self.say(BackendEvent::ApprovalRequested { request_id, tool });
            }
            Incoming::UnknownRequest { request_id, subtype } => {
                // the CLI waits for an answer; this host does not handle the request, and says so
                let line = json!({"type": "control_response", "response": {"subtype": "error", "request_id": request_id, "error": format!("this host does not handle {subtype:?}")}}).to_string();
                self.shared.write_later(line);
            }
            Incoming::Init { .. } | Incoming::ControlResponse { .. } | Incoming::Other | Incoming::Unreadable { .. } => {}
        }
    }
}

fn pump(from_reader: mpsc::Receiver<Msg>, mut child: Child, shared: Arc<Shared>, sink: BackendSink, tail: Arc<Mutex<Vec<u8>>>, tail_done: Arc<AtomicBool>) {
    let mut pump = Pump { shared: shared.clone(), sink, batcher: TextBatcher::new(), reported: false };
    let mut framer = LineFramer::new();
    loop {
        let msg = match pump.batcher.deadline() {
            Some(deadline) => match from_reader.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                Ok(msg) => msg,
                Err(RecvTimeoutError::Timeout) => {
                    if let Some(text) = pump.batcher.due(Instant::now()) {
                        pump.say(BackendEvent::Text(text));
                    }
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => Msg::Closed,
            },
            None => from_reader.recv().unwrap_or(Msg::Closed),
        };
        match msg {
            Msg::Out(bytes) => {
                for frame in framer.push(&bytes) {
                    pump.frame(frame);
                }
            }
            Msg::Closed => {
                for frame in framer.finish() {
                    pump.frame(frame);
                }
                pump.flush_text();
                let status = reap(&mut child, &shared);
                if !pump.reported && !shared.stopping.load(Ordering::SeqCst) {
                    let wait_until = Instant::now() + Duration::from_millis(200);
                    while !tail_done.load(Ordering::SeqCst) && Instant::now() < wait_until {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    let said = String::from_utf8_lossy(&lock(&tail)).trim().to_string();
                    let how = status.as_ref().map(describe_exit).unwrap_or_else(|| "its end could not be read".to_string());
                    let reason = if said.is_empty() { format!("claude ended without being asked ({how})") } else { format!("claude ended without being asked ({how}): {said}") };
                    pump.fail(reason);
                }
                return;
            }
        }
    }
}

/// Waits for the process to be gone and reaps it, without holding the lock `stop` needs for longer than a check: a
/// process that closed its output and does not end is ended after a grace period.
fn reap(child: &mut Child, shared: &Shared) -> Option<ExitStatus> {
    let deadline = Instant::now() + EXIT_GRACE;
    loop {
        {
            let mut slot = lock(&shared.tree);
            match child.try_wait() {
                Ok(Some(status)) => {
                    // what the process left running goes with it (a job object ends them when it is closed), and from
                    // here its id is no longer ours to signal
                    slot.take();
                    return Some(status);
                }
                Ok(None) => {
                    if Instant::now() >= deadline {
                        if let Some(tree) = slot.as_ref() {
                            tree.kill();
                        }
                    }
                }
                Err(_) => {
                    slot.take();
                    return None;
                }
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}
