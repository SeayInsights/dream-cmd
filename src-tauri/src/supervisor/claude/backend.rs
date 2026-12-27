//! The Claude backend: one long-lived `claude -p` process per session, spoken to over `stream-json` (ADR 0009, 0018).
//!
//! What a session needs of it, and how it is met:
//! - `send`, `interrupt` and `answer_approval` write a line to the process; one thread owns its stdin, so a write that
//!   is stuck (a process that stopped reading) blocks only its caller, and `stop` still ends the process.
//! - `stop` ends the program and everything it started (`ProcessTree`: a job object on Windows, which also ends them
//!   if the app itself dies; a process group on Unix, which does not), without waiting for any other call. If the system
//!   refused the job, the program itself is still ended.
//! - what the process prints is read by one thread that frames it, and one that turns it into `BackendEvent`s:
//!   text batched (`batch`), a turn's end by the CLI's own `result` line, a failure when the process ends unasked.
//! - the CLI is given an environment built here, never the app's own (`launch::scrub_environment`).
//! - the supervisor's log holds one request for an approval at a time: a second request of the CLI waits here until the
//!   first is answered or its turn ends.

use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{Read, Write};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::batch::TextBatcher;
use super::launch::{arguments, is_trusted, scrub_environment, session_uuid, ClaudeOptions, Mode, Settings};
use super::stream::{classify, clip, clip_end, drop_partial_start, plain, Frame, Incoming, LineFramer, MAX_LINE_BYTES};
use crate::process_tree::ProcessTree;
use crate::supervisor::backend::{summarize_tool_input, BackendEvent, BackendFactory, BackendSink, GateLimit, SessionBackend, StartSpec, ToolAccess, ToolAccessProvider};

/// The name a session gives to ask for this backend.
pub const BACKEND_NAME: &str = "claude";

/// How long a request that is not a user turn (an interrupt, an answer) waits for its line to be taken by the process.
const CONTROL_WAIT: Duration = Duration::from_secs(5);
/// How long a process that has closed its output has to end before it is ended.
const EXIT_GRACE: Duration = Duration::from_secs(5);
/// How long the readers of the resume question's output have, once the process has ended, before what holds the pipes is ended.
const READER_GRACE: Duration = Duration::from_secs(2);
/// How much of the end of stderr is kept to say why a process failed. With what is said before it, a reason stays under the
/// 4096 bytes the supervisor keeps, so the end of stderr, where a program says why it died, is what is kept.
const STDERR_TAIL: usize = 3500;
/// How much raw stderr is held: more than is shown, so that the escape sequences are removed and secrets are masked in a text
/// that reaches past the cut, and a key that straddles the cut is masked whole before it is made (a key is far shorter than this).
const STDERR_HELD: usize = STDERR_TAIL + 512;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// What the owner wrote for the agent with this id, read when a session starts or resumes. A new conversation records it; a resumed
/// agent's session is told not to reuse the record (`ClaudeOptions::reread_instructions`), so an edit applies to the next resume too.
/// `Ok(None)`: nothing is written, or the agent is gone. `Err`: it could not be read, and the session is not started without it.
pub type InstructionsOf = crate::supervisor::backend::AgentInstructions;

pub struct ClaudeFactory {
    options: ClaudeOptions,
    instructions: Option<InstructionsOf>,
    /// The tools Dream Command hosts for a session that is an agent (ADR 0022), if the app offers any.
    tools: Option<Arc<dyn ToolAccessProvider>>,
}

impl ClaudeFactory {
    pub fn new(options: ClaudeOptions) -> ClaudeFactory {
        ClaudeFactory { options, instructions: None, tools: None }
    }

    /// A session that is an agent's is given the agent's instructions: this says where to read them.
    pub fn with_instructions(mut self, of: InstructionsOf) -> ClaudeFactory {
        self.instructions = Some(of);
        self
    }

    /// The same factory, giving a session that is an agent the tools `provider` offers.
    pub fn with_tool_access(mut self, provider: Arc<dyn ToolAccessProvider>) -> ClaudeFactory {
        self.tools = Some(provider);
        self
    }
}

impl BackendFactory for ClaudeFactory {
    /// ADR 0019 ("a tool the owner's own settings allow is not gated"): the CLI decides by the settings it reads before it asks the
    /// host. When the host decides the approvals, it gives the CLI a hook of its own that says `ask` for every tool
    /// (`HOST_ASK_SETTINGS`), which the CLI was seen to put before a hook's `allow` and a rule's allow (work order e65420ef), so
    /// what is left is the hook failing: a hook that fails lets the CLI go on by the settings alone. When nothing is asked (the CLI
    /// refuses what would prompt), what the settings already allow runs with no request, and which settings are read depends on how
    /// the sessions start.
    fn gate_limits(&self) -> Vec<GateLimit> {
        let limit = match (self.options.approvals, self.options.settings) {
            (super::launch::Approvals::AskHost, _) => GateLimit {
                what: "a tool, if the CLI does not run the host's own hook that makes it ask",
                why: "a hook that fails lets the CLI decide by the settings alone, so a tool they allow would run with no request and no rule or profile could deny it; the host's hook is `echo`, run by the CLI's shell, and its failure was not tried (ADR 0019)",
            },
            (_, Settings::Owner) => GateLimit {
                what: "a tool the owner's own settings already allow",
                why: "the CLI decides by the owner's settings before it asks this host, so such a tool runs with no request and no rule or profile can deny it (ADR 0019)",
            },
            (_, Settings::Isolated) => GateLimit {
                what: "a tool the settings of a trusted folder already allow",
                why: "the CLI decides by the folder's own settings before it asks this host, so such a tool runs with no request and no rule or profile can deny it (ADR 0019)",
            },
        };
        vec![limit]
    }

    fn start(&self, spec: &StartSpec, sink: BackendSink) -> Result<Arc<dyn SessionBackend>, String> {
        if spec.backend != BACKEND_NAME {
            return Err(format!("this factory starts the {BACKEND_NAME:?} backend, not {:?}", spec.backend));
        }
        if !std::path::Path::new(&spec.cwd).is_dir() {
            return Err(format!("the folder {:?} does not exist", spec.cwd));
        }
        let mut environment = scrub_environment(std::env::vars_os());
        crate::profiles::overlay_backend("claude", &mut environment.kept);
        if !environment.removed.is_empty() {
            log::debug!("the Claude backend leaves out {} variables of the app's environment: {}", environment.removed.len(), environment.removed.join(", "));
        }
        // an agent that cannot be told what its owner wrote is not started: it would run without the constraints and nothing would say so
        let instructions = match (spec.agent_id.as_deref(), self.instructions.as_ref()) {
            (Some(id), Some(of)) => of(id).map_err(|why| format!("the instructions of this agent could not be read ({why}), so it was not started without them"))?,
            // an agent's session with no way to read its instructions is the same case, not a plain session
            (Some(_), None) => return Err("this factory has no way to read the instructions of an agent, so the agent was not started without them".to_string()),
            (None, _) => None,
        };
        let uuid = session_uuid(&spec.session_id);
        // A session that was started and never given a turn has no history for the CLI to resume, and the CLI says so by
        // failing: ask it first, with nothing to read. A session with no history is started as a new one; one that did have
        // messages and has none now is not: the owner is told, and the conversation is not quietly replaced by an empty one.
        let mode = if spec.resume {
            match self.session_exists(&uuid, &spec.cwd, &environment.kept)? {
                true => Mode::Resume,
                false if spec.had_messages => {
                    return Err(format!(
                        "the CLI no longer has the conversation of session {:?} (it was deleted or has expired), so it cannot be continued: end this session and start another",
                        spec.session_id
                    ))
                }
                false => Mode::New,
            }
        } else {
            Mode::New
        };
        // only a session that is an agent is offered the tools; the question whether a session can be resumed is asked without them
        let access = if spec.agent_id.is_some() { self.tools.as_ref().and_then(|p| p.access_for(spec)) } else { None };
        let mut command = self.command(&uuid, mode, &spec.cwd, &environment.kept, spec.model.as_deref(), instructions.as_deref(), spec.agent_id.is_some(), access.as_ref());
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        ProcessTree::prepare(&mut command);
        let release = access.map(|a| a.release);
        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(e) => {
                if let Some(release) = &release {
                    release();
                }
                return Err(self.spawn_error(&e));
            }
        };
        let tree = ProcessTree::adopt(&child);
        let stdin = child.stdin.take().ok_or("the process has no input")?;
        let stdout = child.stdout.take().ok_or("the process has no output")?;
        let stderr = child.stderr.take().ok_or("the process has no error output")?;

        let (writes, jobs) = mpsc::channel::<WriteJob>();
        let (to_pump, from_reader) = mpsc::channel::<Msg>();
        let shared = Arc::new(Shared {
            stopping: AtomicBool::new(false),
            proc: Mutex::new(Some(Proc { tree, child })),
            writer: Mutex::new(Some(writes)),
            approvals: Mutex::new(Approvals::default()),
            next_request: AtomicU64::new(1),
            to_pump: Mutex::new(to_pump.clone()),
            release: Mutex::new(release),
        });
        let tail = Arc::new(Mutex::new(Vec::<u8>::new()));
        let tail_done = Arc::new(AtomicBool::new(false));

        let started = (|| {
            spawn_thread("claude-stdin", move || write_loop(stdin, jobs))?;
            spawn_thread("claude-stdout", move || read_loop(stdout, to_pump))?;
            let (stderr_tail, stderr_done) = (tail.clone(), tail_done.clone());
            spawn_thread("claude-stderr", move || keep_tail(stderr, stderr_tail, stderr_done))?;
            let shared = shared.clone();
            spawn_thread("claude-events", move || pump(from_reader, shared, sink, tail, tail_done))
        })();
        if let Err(e) = started {
            // a process that nobody is reading must not be left running
            ClaudeBackend { shared }.stop();
            return Err(e);
        }
        Ok(Arc::new(ClaudeBackend { shared }))
    }
}

impl ClaudeFactory {
    /// `model` is the model the session was started on (an agent's, ADR 0021); it takes the place of the factory's own model for this
    /// start. `None`: the factory's model, which is none unless the app named one. `instructions` are the agent's, for this start only.
    /// `agent`: the session is an agent's, so a resume of it is told not to reuse the system prompt the CLI recorded (`reread_instructions`).
    /// `access`: the tools Dream Command hosts for this session, if it is an agent's and the app offers any.
    fn command(&self, uuid: &str, mode: Mode, cwd: &str, env: &[(std::ffi::OsString, std::ffi::OsString)], model: Option<&str>, instructions: Option<&str>, agent: bool, access: Option<&ToolAccess>) -> Command {
        let mut command = Command::new(&self.options.program);
        let mut options = self.options.clone();
        if let Some(model) = model {
            options.model = Some(model.to_string());
        }
        options.instructions = instructions.map(str::to_string);
        options.reread_instructions = agent;
        // one place makes the arguments for a start and for the question whether a session can be resumed, so a folder that
        // is not trusted is not read by either
        let trusted = is_trusted(&self.options, std::path::Path::new(cwd));
        command.args(arguments(&options, uuid, mode, trusted)).current_dir(cwd).env_clear();
        command.envs(env.iter().map(|(k, v)| (k, v)));
        if let Some(access) = access {
            // the configuration names the token by its variable; the token itself is in the environment and on no command line
            command.args(["--mcp-config", access.mcp_config.as_str()]);
            if access.strict_mcp {
                command.arg("--strict-mcp-config");
            }
            command.envs(access.env.iter().map(|(k, v)| (k, v)));
        }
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
    /// to read, it ends at once, successfully if the session is there and with "No conversation found" if not. The question
    /// is bounded by `probe_timeout` whatever the process leaves running: once it has ended, what still holds its output
    /// is ended and the readers are given a moment, not waited for.
    fn session_exists(&self, uuid: &str, cwd: &str, env: &[(std::ffi::OsString, std::ffi::OsString)]) -> Result<bool, String> {
        // the question is whether the conversation exists; the model does not decide that
        let mut command = self.command(uuid, Mode::Resume, cwd, env, None, None, false, None);
        command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        ProcessTree::prepare(&mut command);
        let mut child = command.spawn().map_err(|e| self.spawn_error(&e))?;
        let tree = ProcessTree::adopt(&child);
        // each reader writes what it reads into a buffer as it goes and says when its stream ended: on a system that does not end
        // what the CLI left running (Unix; see `ProcessTree::kill_after_exit`) a stream can stay open for ever, and what was
        // already read is still the CLI's answer
        let (said, heard) = mpsc::channel::<bool>();
        let out_buf = Arc::new(Mutex::new(Vec::new()));
        let err_buf = Arc::new(Mutex::new(Vec::new()));
        if let Some(mut s) = child.stdout.take() {
            let (said, buf) = (said.clone(), out_buf.clone());
            std::thread::spawn(move || {
                read_capped(&mut s, &buf);
                let _ = said.send(false);
            });
        }
        if let Some(mut s) = child.stderr.take() {
            let (said, buf) = (said.clone(), err_buf.clone());
            std::thread::spawn(move || {
                read_capped(&mut s, &buf);
                let _ = said.send(true);
            });
        }
        drop(said);
        let deadline = Instant::now() + self.options.probe_timeout;
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
                Ok(None) => {
                    tree.kill();
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!("the CLI did not say within {} seconds whether session {uuid} can be resumed", self.options.probe_timeout.as_secs_f64()));
                }
                Err(e) => return Err(format!("could not wait for the CLI: {e}")),
            }
        };
        let (mut err_done, mut out_done) = (false, false);
        let collect_until = Instant::now() + READER_GRACE;
        while !(err_done && out_done) {
            match heard.recv_timeout(collect_until.saturating_duration_since(Instant::now())) {
                Ok(true) => err_done = true,
                Ok(false) => out_done = true,
                Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) => {
                    // something the process started still holds its output: end it where that is safe after the reap, and give the readers a moment more
                    tree.kill_after_exit();
                    let more = Instant::now() + READER_GRACE;
                    while !(err_done && out_done) && Instant::now() < more {
                        match heard.recv_timeout(more.saturating_duration_since(Instant::now())) {
                            Ok(true) => err_done = true,
                            Ok(false) => out_done = true,
                            Err(_) => break,
                        }
                    }
                    break;
                }
            }
        }
        let text = |buf: &Mutex<Vec<u8>>| String::from_utf8_lossy(&buf.lock().unwrap_or_else(|e| e.into_inner())).into_owned();
        let (err_text, out_text) = (text(&err_buf), text(&out_buf));
        if status.success() {
            Ok(true)
        } else if err_text.contains("No conversation found") || out_text.contains("No conversation found") {
            Ok(false)
        } else {
            let words = the_cli_s_words(&err_text, &out_text);
            Err(format!("the CLI could not resume session {uuid} ({}){}", describe_exit(&status), if words.is_empty() { String::new() } else { format!(": {words}") }))
        }
    }
}

/// What the CLI said about why it failed, in its own words: what it wrote to stderr, and if that is nothing, what its
/// `result` lines on stdout said (the CLI prints a long JSON line there before the words, so the whole of stdout is not it).
fn the_cli_s_words(err: &str, out: &str) -> String {
    let err = err.trim();
    if !err.is_empty() {
        return clip(&plain(err), 500);
    }
    let said: Vec<String> = out
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter_map(|v| v.get("result").and_then(Value::as_str).map(str::to_string))
        .filter(|t| !t.trim().is_empty())
        .collect();
    if said.is_empty() {
        clip(&plain(out.trim()), 500)
    } else {
        clip(&plain(&said.join(" ")), 500)
    }
}

/// Reads the stream to its end into `sink`, as it goes, keeping the first 64 KiB.
fn read_capped(stream: &mut impl Read, sink: &Mutex<Vec<u8>>) {
    let mut chunk = [0u8; 4096];
    while let Ok(n) = stream.read(&mut chunk) {
        if n == 0 {
            break;
        }
        let mut buf = sink.lock().unwrap_or_else(|e| e.into_inner());
        if buf.len() < 64 * 1024 {
            buf.extend_from_slice(&chunk[..n]);
        }
    }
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

/// The process and its tree, held until it has been reaped: after that its id may belong to another process.
struct Proc {
    tree: ProcessTree,
    child: Child,
}

/// The tool requests of the CLI: the input of each, to hand back when it is allowed; the one the supervisor has been told
/// of (its log holds one at a time); and those that wait their turn.
#[derive(Default)]
struct Approvals {
    inputs: HashMap<String, Value>,
    announced: Option<String>,
    queued: VecDeque<(String, String, Option<String>)>,
    /// Requests the CLI withdrew whose turn has not ended yet. The supervisor's log still shows the one it was told of as
    /// waiting, and the owner may answer it: that answer is moot, and is not an error.
    withdrawn: HashSet<String>,
}

impl Approvals {
    fn clear(&mut self) {
        self.inputs.clear();
        self.announced = None;
        self.queued.clear();
        self.withdrawn.clear();
    }

    fn forget(&mut self, request_id: &str) {
        self.inputs.remove(request_id);
        self.queued.retain(|(id, _, _)| id != request_id);
        if self.announced.as_deref() == Some(request_id) {
            self.announced = None;
        }
    }
}

struct Shared {
    /// Set when this host ended the process (a stop, or a failure it has reported): its end is then not a failure.
    stopping: AtomicBool,
    proc: Mutex<Option<Proc>>,
    writer: Mutex<Option<Sender<WriteJob>>>,
    approvals: Mutex<Approvals>,
    next_request: AtomicU64,
    /// To tell the thread that speaks for the process that something it waits for has happened.
    to_pump: Mutex<Sender<Msg>>,
    /// What to do once when the process is stopped: the session's token for Dream Command's tools is revoked (ADR 0022).
    release: Mutex<Option<Box<dyn Fn() + Send + Sync>>>,
}

impl Shared {
    /// Ends the program and everything it started. If the system refused the job, the program itself is still ended.
    fn kill(&self) {
        if let Some(p) = lock(&self.proc).as_mut() {
            p.tree.kill();
            let _ = p.child.kill();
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
        let input = {
            let mut approvals = lock(&self.shared.approvals);
            if approvals.withdrawn.remove(request_id) {
                // The CLI took the request back before this answer came, and nobody waits for it: nothing is written. The log
                // was told of the withdrawal, so an answer after it is refused before it gets here; one recorded just before the
                // withdrawal was reported gets here, and is an error and not a success, since it allowed or refused nothing.
                return Err(format!("request {request_id:?} was withdrawn by the CLI before the answer reached it: nothing was allowed or refused"));
            }
            let input = approvals.inputs.get(request_id).cloned().ok_or_else(|| format!("no request {request_id:?} is waiting: it was answered already, or the turn ended"))?;
            if approvals.announced.as_deref() != Some(request_id) {
                return Err(format!("request {request_id:?} has not been put to the owner yet"));
            }
            approvals.forget(request_id);
            input
        };
        let answer = if allow {
            json!({"behavior": "allow", "updatedInput": input})
        } else {
            json!({"behavior": "deny", "message": "The owner did not allow this."})
        };
        let line = json!({"type": "control_response", "response": {"subtype": "success", "request_id": request_id, "response": answer}}).to_string();
        self.shared.write(line, Some(CONTROL_WAIT))?;
        // the next request, if the CLI made one while this was waiting, is put to the owner now
        let _ = lock(&self.shared.to_pump).send(Msg::Promote);
        Ok(())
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
        // the token of this process stops working with it
        if let Some(release) = lock(&self.shared.release).take() {
            release();
        }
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
    /// An answer was written: the next waiting request may be put to the owner.
    Promote,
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
        if tail.len() > STDERR_HELD {
            let cut = tail.len() - STDERR_HELD;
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

    /// Puts the next waiting request to the owner, if none is out.
    fn promote(&mut self) {
        let next = {
            let mut approvals = lock(&self.shared.approvals);
            if approvals.announced.is_some() {
                None
            } else {
                approvals.queued.pop_front().inspect(|(id, _, _)| approvals.announced = Some(id.clone()))
            }
        };
        if let Some((request_id, tool, detail)) = next {
            self.flush_text();
            self.say(BackendEvent::ApprovalRequested { request_id, tool, detail });
        }
    }

    fn incoming(&mut self, incoming: Incoming) {
        match incoming {
            Incoming::Text(text) => {
                // Words after a request that was put to the owner mean the CLI withdrew it and went on, which is how the log reads
                // them too (ADR 0018): the request is moot here as well, and one that waited behind it is put forward.
                let moved_on = {
                    let mut approvals = lock(&self.shared.approvals);
                    match approvals.announced.clone() {
                        Some(id) => {
                            approvals.withdrawn.insert(id.clone());
                            approvals.forget(&id);
                            true
                        }
                        None => false,
                    }
                };
                if let Some(text) = self.batcher.push(&text, Instant::now()) {
                    self.say(BackendEvent::Text(text));
                }
                if moved_on {
                    self.promote();
                }
            }
            Incoming::Result { ok, reason, usage } => {
                self.flush_text();
                lock(&self.shared.approvals).clear();
                if let Some(usage) = usage {
                    self.say(BackendEvent::UsageReported(usage));
                }
                self.say(BackendEvent::TurnEnded { ok, reason });
            }
            Incoming::ToolUses(uses) => {
                // words that came before the tool call are said first, so the thread reads in the order things happened
                self.flush_text();
                for used in uses {
                    self.say(BackendEvent::ToolUsed { tool: used.tool, summary: used.summary, file: used.file });
                }
            }
            Incoming::PermissionRequest { request_id, tool, input } => {
                let detail = summarize_tool_input(&input);
                let announce = {
                    let mut approvals = lock(&self.shared.approvals);
                    approvals.inputs.insert(request_id.clone(), input);
                    if approvals.announced.is_none() {
                        approvals.announced = Some(request_id.clone());
                        true
                    } else {
                        approvals.queued.push_back((request_id.clone(), tool.clone(), detail.clone()));
                        false
                    }
                };
                if announce {
                    self.flush_text();
                    self.say(BackendEvent::ApprovalRequested { request_id, tool, detail });
                }
            }
            Incoming::CancelRequest { request_id } => {
                // A request that was put to the owner and is taken back is said to the log, which still shows the session waiting
                // for it: the session runs again, an answer is refused, and a request that waited behind it is put forward.
                let was_announced = {
                    let mut approvals = lock(&self.shared.approvals);
                    let was_announced = approvals.announced.as_deref() == Some(request_id.as_str());
                    if was_announced {
                        approvals.withdrawn.insert(request_id.clone());
                    }
                    approvals.forget(&request_id);
                    was_announced
                };
                if was_announced {
                    self.say(BackendEvent::ApprovalWithdrawn { request_id });
                    self.promote();
                }
            }
            Incoming::UnknownRequest { request_id, subtype } => {
                // the CLI waits for an answer; this host does not handle the request, and says so
                let line = json!({"type": "control_response", "response": {"subtype": "error", "request_id": request_id, "error": format!("this host does not handle {subtype:?}")}}).to_string();
                self.shared.write_later(line);
            }
            Incoming::UnanswerableRequest { why } => self.fail(format!("the CLI sent a request this host cannot answer, and may be waiting for ever: {why}")),
            // The only requests this host makes of the CLI are interrupts. One the CLI refuses was reported as done by the log
            // (`interrupted`) and the turn goes on: the session is failed with the CLI's own words, and not left to look as the
            // owner asked.
            Incoming::ControlResponse { ok: false, error, .. } => {
                self.fail(format!("the CLI refused a request of this host (an interrupt): {}", error.as_deref().unwrap_or("it gave no reason")))
            }
            Incoming::Init { .. } | Incoming::ControlResponse { .. } | Incoming::Other | Incoming::Unreadable { .. } => {}
        }
    }
}

fn pump(from_reader: mpsc::Receiver<Msg>, shared: Arc<Shared>, sink: BackendSink, tail: Arc<Mutex<Vec<u8>>>, tail_done: Arc<AtomicBool>) {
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
            Msg::Promote => pump.promote(),
            Msg::Closed => {
                for frame in framer.finish() {
                    pump.frame(frame);
                }
                pump.flush_text();
                let status = reap(&shared);
                if !pump.reported && !shared.stopping.load(Ordering::SeqCst) {
                    let wait_until = Instant::now() + Duration::from_millis(200);
                    while !tail_done.load(Ordering::SeqCst) && Instant::now() < wait_until {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    // The text is made plain and masked first and cut after, from the front. Where it begins at a cut (the held window
                    // began in the middle of what was written, or the end of it was cut to what is shown) its first word may be the tail of
                    // a key whose prefix is gone: that word is not shown.
                    let raw = lock(&tail).clone();
                    let masked = plain(String::from_utf8_lossy(&raw).trim());
                    let masked = if raw.len() >= STDERR_HELD { drop_partial_start(&masked) } else { masked.as_str() };
                    let said = if masked.len() > STDERR_TAIL { drop_partial_start(&clip_end(masked, STDERR_TAIL)).to_string() } else { masked.to_string() };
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
fn reap(shared: &Shared) -> Option<ExitStatus> {
    let deadline = Instant::now() + EXIT_GRACE;
    loop {
        {
            let mut slot = lock(&shared.proc);
            let p = slot.as_mut()?;
            match p.child.try_wait() {
                Ok(Some(status)) => {
                    // what the process left running goes with it (a job object ends them when it is closed), and from
                    // here its id is no longer ours to signal
                    slot.take();
                    return Some(status);
                }
                Ok(None) => {
                    if Instant::now() >= deadline {
                        p.tree.kill();
                        let _ = p.child.kill();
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

#[cfg(test)]
mod pump_tests {
    //! What a unit test can hold that no test of a real process can hold on every host: whether the words held back by the
    //! batching are said before a failure, whatever the time the process took to fail. The time is the test's own, so the
    //! 50 ms window cannot end by itself between the words and the failure (breakage row "words held are lost when the
    //! backend fails" survived one run in 23 on a loaded host when only the processes of the stand-in held it).
    use super::*;

    fn pump_holding_words() -> (Pump, Arc<Mutex<Vec<String>>>) {
        let seen: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
        let into = seen.clone();
        let sink: BackendSink = Arc::new(move |e| {
            let line = match e {
                BackendEvent::Text(t) => format!("text:{t}"),
                BackendEvent::Failed(r) => format!("failed:{r}"),
                _ => "other".to_string(),
            };
            lock(&into).push(line);
        });
        let (tx, _rx) = mpsc::channel();
        let shared = Arc::new(Shared {
            stopping: AtomicBool::new(false),
            proc: Mutex::new(None),
            writer: Mutex::new(None),
            approvals: Mutex::new(Approvals::default()),
            next_request: AtomicU64::new(0),
            to_pump: Mutex::new(tx),
            release: Mutex::new(None),
        });
        let mut batcher = TextBatcher::new();
        let t0 = Instant::now();
        assert!(batcher.push("first ", t0).is_some(), "the first words after a quiet moment go out at once");
        assert!(batcher.push("held", t0).is_none(), "words inside the window are held");
        (Pump { shared, sink, batcher, reported: false }, seen)
    }

    #[test]
    fn a_failure_says_the_words_held_before_it_says_the_failure() {
        let (mut pump, seen) = pump_holding_words();
        pump.fail("it broke".to_string());
        assert_eq!(*lock(&seen), vec!["text:held".to_string(), "failed:it broke".to_string()]);
    }
}
