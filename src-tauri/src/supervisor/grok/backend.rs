//! The Grok backend: one long-lived `grok agent --no-leader stdio` process per session, spoken to in ACP
//! JSON-RPC 2.0 over stdio (ADR 0009, ADR 0027).
//!
//! The process is its own: stdin, stdout, a masked stderr tail, and an event pump. It is killed when the session ends.
//! The process is adopted into a `ProcessTree`. It receives an allow-listed environment, never the app's own.
//! Handshake runs `initialize`, then `session/load` (discarding replayed `session/update` notifications) or
//! `session/new`, then `session/set_config_option` when a model was named.

use std::collections::{HashMap, VecDeque};
use std::io::{Read, Write};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde_json::Value;

use super::launch::{arguments, capture, environment, signed_in_text, Approvals, GrokOptions, SessionRecord};
use super::protocol::{self, classify, id_key, Message, PermissionInfo};
use crate::process_tree::ProcessTree;
use crate::supervisor::backend::{BackendEvent, BackendFactory, BackendSink, GateLimit, SessionBackend, StartSpec, ToolAccessProvider};
use crate::supervisor::claude::batch::TextBatcher;
use crate::supervisor::claude::stream::{clip, clip_end, drop_partial_start, plain, Frame, LineFramer, MAX_LINE_BYTES};
use crate::supervisor::claude::InstructionsOf;

/// The name a session or agent gives to ask for this backend.
pub const BACKEND_NAME: &str = "grok";

const CONTROL_WAIT: Duration = Duration::from_secs(5);
const EXIT_GRACE: Duration = Duration::from_secs(5);
const STDERR_TAIL: usize = 3500;
const STDERR_HELD: usize = STDERR_TAIL + 512;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub struct GrokFactory {
    options: GrokOptions,
    instructions: Option<InstructionsOf>,
    tools: Option<Arc<dyn ToolAccessProvider>>,
}

impl GrokFactory {
    pub fn new(options: GrokOptions) -> GrokFactory {
        GrokFactory { options, instructions: None, tools: None }
    }

    pub fn with_instructions(mut self, of: InstructionsOf) -> GrokFactory {
        self.instructions = Some(of);
        self
    }

    pub fn with_tool_access(mut self, provider: Arc<dyn ToolAccessProvider>) -> GrokFactory {
        self.tools = Some(provider);
        self
    }
}

impl BackendFactory for GrokFactory {
    /// ADR 0027. A write was seen to ask. The OS sandbox is not enforced by Grok 1.0.116 on Windows.
    fn gate_limits(&self) -> Vec<GateLimit> {
        vec![
            GateLimit {
                what: "an operating-system sandbox around the process",
                why: "Grok 1.0.116 on Windows reports that this build has no sandbox enforcement, so Dream Command does not pass --sandbox and a command the gate allows still runs with the owner's own rights (ADR 0027)",
            },
            GateLimit {
                what: "a shell command when the profile asks",
                why: "Grok 1.0.116 does not ask about a shell command, so an Ask on commands is held closed with --deny Bash(*) and the shell tool names, the same flags as a Deny (ADR 0027)",
            },
        ]
    }

    fn start(&self, spec: &StartSpec, sink: BackendSink) -> Result<Arc<dyn SessionBackend>, String> {
        if spec.backend != BACKEND_NAME {
            return Err(format!("this factory starts the {BACKEND_NAME:?} backend, not {:?}", spec.backend));
        }
        if !std::path::Path::new(&spec.cwd).is_dir() {
            return Err(format!("the folder {:?} does not exist", spec.cwd));
        }

        let instructions = match (spec.agent_id.as_deref(), self.instructions.as_ref()) {
            (Some(id), Some(of)) => of(id).map_err(|why| format!("the instructions of this agent could not be read ({why}), so it was not started without them"))?,
            (Some(_), None) => return Err("this factory has no way to read the instructions of an agent, so the agent was not started without them".to_string()),
            (None, _) => None,
        };

        let record = self.options.state_dir.as_deref().map(SessionRecord::new);
        let known_session = match (&record, spec.resume) {
            (Some(record), true) => record.get(&spec.session_id)?,
            _ => None,
        };
        if spec.resume && known_session.is_none() && spec.had_messages {
            return Err(format!(
                "this host has no record of the Grok session of {:?}, so its conversation cannot be continued: end this session and start another",
                spec.session_id
            ));
        }

        let access = if spec.agent_id.is_some() { self.tools.as_ref().and_then(|p| p.access_for(spec)) } else { None };
        // `session/new` reports an mcp_merge phase, so a user's other MCP servers may still be loaded.
        if let Some(a) = access.as_ref().filter(|a| a.strict_mcp) {
            (a.release)();
            return Err("strict MCP mode is not yet supported for Grok sessions: turn strict mode off for this agent or use the Claude backend".to_string());
        }
        let mcp_servers = match access.as_ref() {
            Some(a) => match protocol::acp_mcp_servers(a) {
                Ok(list) => list,
                Err(e) => {
                    (a.release)();
                    return Err(e);
                }
            },
            None => Vec::new(),
        };
        let release = access.map(|a| a.release);

        let mut environment = environment(std::env::vars_os());
        crate::profiles::overlay_backend("grok", &mut environment.kept);
        if !environment.removed.is_empty() {
            log::debug!("the Grok backend leaves out {} variables of the app's environment: {}", environment.removed.len(), environment.removed.join(", "));
        }

        let program = if self.options.program == std::path::Path::new("grok") { super::launch::default_program() } else { self.options.program.clone() };
        if self.options.check_sign_in && !self.options.sign_in_cached() {
            let signed_in = capture(&program, &["models"], &environment.kept, Duration::from_secs(20))
                .map(|(code, text)| signed_in_text(&text, code))
                .unwrap_or(false);
            if !signed_in {
                if let Some(release) = &release {
                    release();
                }
                return Err("Grok is not signed in. Sign in with `grok login`, then start the session again.".to_string());
            }
            self.options.remember_signed_in();
        }
        let holds = self.options.holds.as_ref().map(|holds| holds(spec)).unwrap_or_default();
        let mut command = Command::new(&program);
        command.args(arguments(&holds)).current_dir(&spec.cwd).env_clear();
        command.envs(environment.kept.iter().map(|(k, v)| (k, v)));
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000);
        }
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        ProcessTree::prepare(&mut command);

        let mut child = match command.spawn() {
            Ok(child) => child,
            Err(e) => {
                if let Some(release) = &release {
                    release();
                }
                return Err(self.spawn_error(&program, &e));
            }
        };
        let tree = ProcessTree::adopt(&child);
        let stdin = match child.stdin.take() {
            Some(s) => s,
            None => {
                tree.kill();
                if let Some(r) = &release {
                    r();
                }
                return Err("the process has no input".to_string());
            }
        };
        let stdout = match child.stdout.take() {
            Some(s) => s,
            None => {
                tree.kill();
                if let Some(r) = &release {
                    r();
                }
                return Err("the process has no output".to_string());
            }
        };
        let stderr = match child.stderr.take() {
            Some(s) => s,
            None => {
                tree.kill();
                if let Some(r) = &release {
                    r();
                }
                return Err("the process has no error output".to_string());
            }
        };

        let (writes, jobs) = mpsc::channel::<WriteJob>();
        let (to_pump, from_reader) = mpsc::channel::<Msg>();
        let shared = Arc::new(Shared {
            stopping: AtomicBool::new(false),
            proc: Mutex::new(Some(Proc { tree, child })),
            writer: Mutex::new(Some(writes)),
            state: Mutex::new(State::default()),
            next_id: AtomicU64::new(1),
            to_pump: Mutex::new(to_pump.clone()),
            release: Mutex::new(release),
            approvals: self.options.approvals,
        });
        let tail = Arc::new(Mutex::new(Vec::<u8>::new()));
        let tail_done = Arc::new(AtomicBool::new(false));
        let threads = (|| {
            spawn_thread("grok-stdin", move || write_loop(stdin, jobs))?;
            spawn_thread("grok-stdout", move || read_loop(stdout, to_pump))?;
            let (stderr_tail, stderr_done) = (tail.clone(), tail_done.clone());
            spawn_thread("grok-stderr", move || keep_tail(stderr, stderr_tail, stderr_done))
        })();
        let backend = GrokBackend { shared: shared.clone() };
        if let Err(e) = threads {
            backend.stop();
            reap(&shared);
            return Err(e);
        }

        let mut hello = Handshake {
            shared: shared.clone(),
            from_reader,
            framer: LineFramer::new(),
            held: Vec::new(),
            limit: self.options.handshake_timeout,
            tail: tail.clone(),
        };
        let acp_session_id = match self.handshake(&mut hello, spec, known_session, record.as_ref(), &mcp_servers, instructions.as_deref()) {
            Ok(id) => id,
            Err(e) => {
                backend.stop();
                reap(&shared);
                return Err(e);
            }
        };
        lock(&shared.state).session_id = Some(acp_session_id);
        let Handshake { from_reader, framer, held, .. } = hello;
        let for_reap = shared.clone();
        let started = spawn_thread("grok-events", move || pump(from_reader, framer, held, shared, sink, tail, tail_done));
        if let Err(e) = started {
            backend.stop();
            reap(&for_reap);
            return Err(e);
        }
        Ok(Arc::new(backend))
    }
}

impl GrokFactory {
    fn spawn_error(&self, program: &std::path::Path, e: &std::io::Error) -> String {
        let program = program.display().to_string();
        if e.kind() == std::io::ErrorKind::NotFound {
            format!("could not start {program:?}: it was not found. Install Grok Build, then sign in with `grok login`.")
        } else {
            format!("could not start {program:?}: {e}")
        }
    }

    fn handshake(
        &self,
        hello: &mut Handshake,
        spec: &StartSpec,
        known_session: Option<String>,
        record: Option<&SessionRecord>,
        mcp_servers: &[Value],
        instructions: Option<&str>,
    ) -> Result<String, String> {
        hello.call("initialize", false, |id| protocol::initialize(id))?;
        let acp_session_id = if let Some(existing) = known_session {
            match hello.call("session/load", true, |id| protocol::session_load(id, &existing, &spec.cwd, mcp_servers, instructions)) {
                Ok(_) => existing,
                Err(e) if spec.had_messages => return Err(format!("the Grok server could not continue the conversation of session {:?}: {e}", spec.session_id)),
                Err(_) => new_session(hello, spec, record, mcp_servers, instructions)?,
            }
        } else {
            new_session(hello, spec, record, mcp_servers, instructions)?
        };
        if let Some(model) = spec.model.as_deref().or(self.options.model.as_deref()) {
            hello.call("session/set_config_option", false, |id| protocol::session_set_model(id, &acp_session_id, model))?;
        }
        Ok(acp_session_id)
    }
}

fn new_session(hello: &mut Handshake, spec: &StartSpec, record: Option<&SessionRecord>, mcp_servers: &[Value], instructions: Option<&str>) -> Result<String, String> {
    let started = hello.call("session/new", false, |id| protocol::session_new(id, &spec.cwd, mcp_servers, instructions))?;
    let id = started.get("sessionId").and_then(Value::as_str).ok_or("`session/new` answered without a sessionId")?.to_string();
    if let Some(record) = record {
        record.put(&spec.session_id, &id)?;
    }
    Ok(id)
}

struct Handshake {
    shared: Arc<Shared>,
    from_reader: mpsc::Receiver<Msg>,
    framer: LineFramer,
    held: Vec<Message>,
    limit: Duration,
    tail: Arc<Mutex<Vec<u8>>>,
}

impl Handshake {
    fn explain(&self, why: String) -> String {
        let deadline = Instant::now() + Duration::from_millis(500);
        while lock(&self.tail).is_empty() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        std::thread::sleep(Duration::from_millis(50));
        let said = clip_end(&plain(String::from_utf8_lossy(&lock(&self.tail)).trim()), 500);
        if said.is_empty() { why } else { format!("{why}; the process said: {said}") }
    }

    fn call(&mut self, method: &str, drop_session_updates: bool, make: impl FnOnce(u64) -> String) -> Result<Value, String> {
        let id = self.shared.next_id.fetch_add(1, Ordering::SeqCst);
        self.shared.write(make(id), Some(CONTROL_WAIT)).map_err(|e| self.explain(e))?;
        let deadline = Instant::now() + self.limit;
        loop {
            let msg = match self.from_reader.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                Ok(msg) => msg,
                Err(RecvTimeoutError::Timeout) => return Err(format!("the Grok server did not answer `{method}` within {} seconds", self.limit.as_secs_f64())),
                Err(RecvTimeoutError::Disconnected) => Msg::Closed,
            };
            match msg {
                Msg::Out(bytes) => {
                    for frame in self.framer.push(&bytes) {
                        match frame {
                            Frame::TooLong { bytes } => return Err(format!("the Grok server printed a line of {bytes} bytes, over the {MAX_LINE_BYTES} a session accepts")),
                            Frame::Line(line) => match classify(&line) {
                                Message::Response { id: got, result } if got == Value::from(id) => return Ok(result),
                                Message::Error { id: got, message, .. } if got == Value::from(id) => {
                                    return Err(format!("the Grok server refused `{method}`: {}", clip(&plain(&message), 500)));
                                }
                                Message::Notification { method: ref m, .. } if drop_session_updates && m == "session/update" => {}
                                other => self.held.push(other),
                            },
                        }
                    }
                }
                Msg::Closed => {
                    std::thread::sleep(Duration::from_millis(100));
                    let said = clip_end(&plain(String::from_utf8_lossy(&lock(&self.tail)).trim()), 500);
                    return Err(if said.is_empty() {
                        format!("the Grok process ended before it answered `{method}`")
                    } else {
                        format!("the Grok process ended before it answered `{method}`: {said}")
                    });
                }
                Msg::Promote => {}
            }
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

struct WriteJob {
    line: String,
    done: Option<Sender<Result<(), String>>>,
}

struct Proc {
    tree: ProcessTree,
    child: Child,
}

struct Pending {
    rpc_id: Value,
    info: PermissionInfo,
}

#[derive(Default)]
struct State {
    session_id: Option<String>,
    active_prompt: Option<u64>,
    pending: HashMap<String, Pending>,
    announced: Option<String>,
    queued: VecDeque<(String, String, Option<String>)>,
}

impl State {
    fn clear_turn(&mut self) {
        self.active_prompt = None;
        self.pending.clear();
        self.announced = None;
        self.queued.clear();
    }
}

struct Shared {
    stopping: AtomicBool,
    proc: Mutex<Option<Proc>>,
    writer: Mutex<Option<Sender<WriteJob>>>,
    state: Mutex<State>,
    next_id: AtomicU64,
    to_pump: Mutex<Sender<Msg>>,
    release: Mutex<Option<Box<dyn Fn() + Send + Sync>>>,
    approvals: Approvals,
}

impl Shared {
    fn kill(&self) {
        if let Some(p) = lock(&self.proc).as_mut() {
            p.tree.kill();
            let _ = p.child.kill();
        }
    }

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

    fn write_later(&self, line: String) {
        if let Some(writer) = lock(&self.writer).as_ref() {
            let _ = writer.send(WriteJob { line, done: None });
        }
    }
}

pub struct GrokBackend {
    shared: Arc<Shared>,
}

impl SessionBackend for GrokBackend {
    fn send(&self, text: &str) -> Result<(), String> {
        let (id, session_id) = {
            let mut state = lock(&self.shared.state);
            let session_id = state.session_id.clone().ok_or("the session has no Grok session id")?;
            if state.active_prompt.is_some() {
                return Err("a turn is already running".to_string());
            }
            let id = self.shared.next_id.fetch_add(1, Ordering::SeqCst);
            state.active_prompt = Some(id);
            (id, session_id)
        };
        let written = self.shared.write(protocol::session_prompt(id, &session_id, text), None);
        if written.is_err() {
            let mut state = lock(&self.shared.state);
            if state.active_prompt == Some(id) {
                state.active_prompt = None;
            }
        }
        written
    }

    fn answer_approval(&self, request_id: &str, allow: bool) -> Result<(), String> {
        let pending = {
            let mut state = lock(&self.shared.state);
            if state.announced.as_deref() != Some(request_id) {
                return Err(if state.pending.contains_key(request_id) {
                    format!("request {request_id:?} has not been put to the owner yet")
                } else {
                    format!("no request {request_id:?} is waiting: it was answered already, withdrawn, or the turn ended")
                });
            }
            state.announced = None;
            state.pending.remove(request_id).ok_or_else(|| format!("no request {request_id:?} is waiting"))?
        };
        let option = if allow { &pending.info.allow_option } else { &pending.info.deny_option };
        self.shared.write(protocol::permission_answer(&pending.rpc_id, option), Some(CONTROL_WAIT))?;
        let _ = lock(&self.shared.to_pump).send(Msg::Promote);
        Ok(())
    }

    fn interrupt(&self) -> Result<(), String> {
        if self.shared.stopping.load(Ordering::SeqCst) {
            return Err("the session's process has ended".to_string());
        }
        let session_id = lock(&self.shared.state).session_id.clone().ok_or("the session has no Grok session id")?;
        self.shared.write(protocol::session_cancel(&session_id), Some(CONTROL_WAIT))
    }

    fn stop(&self) {
        self.shared.stopping.store(true, Ordering::SeqCst);
        self.shared.kill();
        lock(&self.shared.writer).take();
        if let Some(release) = lock(&self.shared.release).take() {
            release();
        }
    }
}

impl Drop for GrokBackend {
    fn drop(&mut self) {
        self.stop();
    }
}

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
    reported: bool,
}

impl Pump {
    fn say(&self, event: BackendEvent) {
        if !self.shared.stopping.load(Ordering::SeqCst) {
            (self.sink)(event);
        }
    }

    fn flush_text(&mut self) {
        if let Some(text) = self.batcher.take(Instant::now()) {
            self.say(BackendEvent::Text(text));
        }
    }

    fn fail(&mut self, reason: String) {
        self.flush_text();
        self.reported = true;
        self.say(BackendEvent::Failed(reason));
        self.shared.stopping.store(true, Ordering::SeqCst);
        self.shared.kill();
    }

    fn frame(&mut self, frame: Frame) {
        match frame {
            Frame::TooLong { bytes } => self.fail(format!("the Grok server printed a line of {bytes} bytes, over the {MAX_LINE_BYTES} a session accepts")),
            Frame::Line(line) => self.message(classify(&line)),
        }
    }

    fn promote(&mut self) {
        let next = {
            let mut state = lock(&self.shared.state);
            if state.announced.is_some() {
                None
            } else {
                state.queued.pop_front().inspect(|(id, _, _)| approvals_mark(&mut state.announced, id))
            }
        };
        if let Some((request_id, tool, detail)) = next {
            self.flush_text();
            self.say(BackendEvent::ApprovalRequested { request_id, tool, detail });
        }
    }

    fn message(&mut self, message: Message) {
        match message {
            Message::Notification { method, params } => self.notification(&method, &params),
            Message::Request { id, method, params } => self.request(id, &method, &params),
            Message::Response { id, result } => self.response(&id, &result),
            Message::Error { id, code, message } => self.error(&id, code, &message),
            Message::Unreadable { why } => log::debug!("the Grok backend ignored a line: {why}"),
        }
    }

    fn notification(&mut self, method: &str, params: &Value) {
        if method == "session/update" {
            if let Some(text) = protocol::text_of_update(params) {
                if let Some(text) = self.batcher.push(text, Instant::now()) {
                    self.say(BackendEvent::Text(text));
                }
            }
        }
    }

    fn request(&mut self, rpc_id: Value, method: &str, params: &Value) {
        if method != "session/request_permission" {
            self.shared.write_later(protocol::error(&rpc_id, protocol::METHOD_NOT_FOUND, &format!("this host does not handle {method}")));
            return;
        }
        let info = protocol::parse_permission(params);
        if self.shared.approvals == Approvals::Refuse {
            self.shared.write_later(protocol::permission_answer(&rpc_id, &info.deny_option));
            return;
        }
        let key = format!("grok-{}", id_key(&rpc_id));
        let tool = info.tool.clone();
        let detail = info.detail.clone();
        let announce = {
            let mut state = lock(&self.shared.state);
            state.pending.insert(key.clone(), Pending { rpc_id, info });
            if state.announced.is_none() {
                state.announced = Some(key.clone());
                true
            } else {
                state.queued.push_back((key.clone(), tool.clone(), detail.clone()));
                false
            }
        };
        if announce {
            self.flush_text();
            self.say(BackendEvent::ApprovalRequested { request_id: key, tool, detail });
        }
    }

    fn response(&mut self, id: &Value, result: &Value) {
        let is_active = {
            let state = lock(&self.shared.state);
            state.active_prompt.is_some_and(|p| *id == Value::from(p))
        };
        if !is_active {
            return;
        }
        self.flush_text();
        let pending_to_cancel: Vec<Value> = {
            let mut state = lock(&self.shared.state);
            let pending = state.pending.drain().map(|(_, p)| p.rpc_id).collect();
            state.clear_turn();
            pending
        };
        for rpc_id in pending_to_cancel {
            self.shared.write_later(protocol::permission_cancelled(&rpc_id));
        }
        if let Some(usage) = crate::supervisor::usage::usage_of(result) {
            self.say(BackendEvent::UsageReported(usage));
        }
        let (ok, reason) = protocol::turn_end(result);
        self.say(BackendEvent::TurnEnded { ok, reason });
    }

    fn error(&mut self, id: &Value, code: i64, message: &str) {
        let is_active = {
            let state = lock(&self.shared.state);
            state.active_prompt.is_some_and(|p| *id == Value::from(p))
        };
        if !is_active {
            return;
        }
        self.flush_text();
        let pending_to_cancel: Vec<Value> = {
            let mut state = lock(&self.shared.state);
            let pending = state.pending.drain().map(|(_, p)| p.rpc_id).collect();
            state.clear_turn();
            pending
        };
        for rpc_id in pending_to_cancel {
            self.shared.write_later(protocol::permission_cancelled(&rpc_id));
        }
        self.say(BackendEvent::TurnEnded {
            ok: false,
            reason: Some(format!("the Grok server failed the turn ({code}): {}", clip(&plain(message), 500))),
        });
    }
}

fn approvals_mark(slot: &mut Option<String>, id: &str) {
    *slot = Some(id.to_string());
}

fn pump(from_reader: mpsc::Receiver<Msg>, mut framer: LineFramer, held: Vec<Message>, shared: Arc<Shared>, sink: BackendSink, tail: Arc<Mutex<Vec<u8>>>, tail_done: Arc<AtomicBool>) {
    let mut pump = Pump { shared: shared.clone(), sink, batcher: TextBatcher::new(), reported: false };
    for message in held {
        pump.message(message);
    }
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
                    let raw = lock(&tail).clone();
                    let masked = plain(String::from_utf8_lossy(&raw).trim());
                    let masked = if raw.len() >= STDERR_HELD { drop_partial_start(&masked) } else { masked.as_str() };
                    let said = if masked.len() > STDERR_TAIL { drop_partial_start(&clip_end(masked, STDERR_TAIL)).to_string() } else { masked.to_string() };
                    let how = status.as_ref().map(describe_exit).unwrap_or_else(|| "its end could not be read".to_string());
                    let reason = if said.is_empty() {
                        format!("grok ended without being asked ({how})")
                    } else {
                        format!("grok ended without being asked ({how}): {said}")
                    };
                    pump.fail(reason);
                }
                return;
            }
        }
    }
}

fn reap(shared: &Shared) -> Option<ExitStatus> {
    let deadline = Instant::now() + EXIT_GRACE;
    loop {
        {
            let mut slot = lock(&shared.proc);
            let p = slot.as_mut()?;
            match p.child.try_wait() {
                Ok(Some(status)) => {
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
