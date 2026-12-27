//! The Codex backend: one long-lived `codex app-server` process per session, spoken to in JSON-RPC over stdio (ADR 0009, 0020).
//!
//! It meets the same interface the Claude backend does (`SessionBackend`), and is built the same way:
//! - one thread owns the process's input; `send`, `interrupt` and `answer_approval` queue a line, so a process that stopped
//!   reading blocks only its caller, and `stop` still ends the process (`ProcessTree`: the program and what it started).
//! - one thread reads the output, one keeps the tail of stderr, and one (`pump`) turns what the server says into `BackendEvent`s.
//! - the process is given an environment made here from a list of what it may have (`launch::environment`), never the app's own.
//! - the start is the handshake: `initialize`, `initialized`, the model (named, not the owner's configured default), and
//!   `thread/start` or `thread/resume`. A start that cannot finish it fails, with the server's own words.
//! - the supervisor's log holds one request for an approval at a time: a second request of the server waits here until the
//!   first is answered or withdrawn, or its turn ends.
//! - what this backend does not handle is declined in the protocol's own shape and said when the turn ends, never left to wait.

use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{Read, Write};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::launch::{arguments, codex_home, environment, mcp_server_names, mcp_server_overrides, CodexOptions, McpServers, Sandbox, ThreadRecord};
use super::protocol::{self, classify, Asked, Message};
use crate::process_tree::ProcessTree;
use crate::supervisor::backend::{put_forward, summarize_tool_input, AgentInstructions, BackendEvent, BackendFactory, BackendSink, GateLimit, SessionBackend, StartSpec, ToolAccessProvider};
use crate::supervisor::claude::batch::TextBatcher;
use crate::supervisor::claude::stream::{clip, clip_end, drop_partial_start, plain, Frame, LineFramer, MAX_LINE_BYTES};

/// The name a session gives to ask for this backend.
pub const BACKEND_NAME: &str = "codex";

const CONTROL_WAIT: Duration = Duration::from_secs(5);
const EXIT_GRACE: Duration = Duration::from_secs(5);
const STDERR_TAIL: usize = 3500;
const STDERR_HELD: usize = STDERR_TAIL + 512;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub struct CodexFactory {
    options: CodexOptions,
    instructions: Option<AgentInstructions>,
    tools: Option<Arc<dyn ToolAccessProvider>>,
}

impl CodexFactory {
    pub fn new(options: CodexOptions) -> CodexFactory {
        CodexFactory { options, instructions: None, tools: None }
    }

    pub fn with_instructions(mut self, of: AgentInstructions) -> CodexFactory {
        self.instructions = Some(of);
        self
    }

    pub fn with_tool_access(mut self, provider: Arc<dyn ToolAccessProvider>) -> CodexFactory {
        self.tools = Some(provider);
        self
    }
}

impl BackendFactory for CodexFactory {
    /// ADR 0020 ("What the backend can and cannot make the gate enforce"): the server asks the host about a file change and about a
    /// command it does not itself judge safe; what it does not ask about, the gate never sees.
    fn gate_limits(&self) -> Vec<GateLimit> {
        let mut limits = vec![GateLimit {
            what: "a command the server judges safe, such as reading a file or a folder",
            why: "the server runs it without asking this host, so the gate never sees it and a profile that denies commands does not stop it (ADR 0020)",
        }];
        if self.options.sandbox == Sandbox::FullAccess {
            limits.push(GateLimit {
                what: "what a command that was allowed does, or one the server judges safe",
                why: "the session has no sandbox (the owner chose full access, work order 76d12400), so such a command runs with the owner's own rights and nothing but the gate's answer stood in front of it (ADR 0020)",
            });
        }
        limits
    }

    fn start(&self, spec: &StartSpec, sink: BackendSink) -> Result<Arc<dyn SessionBackend>, String> {
        if spec.backend != BACKEND_NAME {
            return Err(format!("this factory starts the {BACKEND_NAME:?} backend, not {:?}", spec.backend));
        }
        if let Some(why) = self.options.refused() {
            return Err(why);
        }
        if !std::path::Path::new(&spec.cwd).is_dir() {
            return Err(format!("the folder {:?} does not exist", spec.cwd));
        }
        let instructions = match (spec.agent_id.as_deref(), self.instructions.as_ref()) {
            (Some(id), Some(of)) => of(id).map_err(|why| format!("the instructions of this agent could not be read ({why}), so it was not started without them"))?,
            (Some(_), None) => return Err("this factory has no way to read the instructions of an agent, so the agent was not started without them".to_string()),
            (None, _) => None,
        };
        // the record is read before anything is started, so a record that cannot be read stops a resume at once
        let record = self.options.state_dir.as_deref().map(ThreadRecord::new);
        let known_thread = match (&record, spec.resume) {
            (Some(record), true) => record.get(&spec.session_id)?,
            _ => None,
        };
        if spec.resume && known_thread.is_none() && spec.had_messages {
            return Err(format!("this host has no record of the Codex thread of session {:?}, so its conversation cannot be continued: end this session and start another", spec.session_id));
        }

        let mut environment = environment(std::env::vars_os());
        crate::profiles::overlay_backend("codex", &mut environment.kept);
        if !environment.removed.is_empty() {
            log::debug!("the Codex backend leaves out {} variables of the app's environment: {}", environment.removed.len(), environment.removed.join(", "));
        }
        let configured = if self.options.mcp_servers == McpServers::None {
            match codex_home(&|name| environment.kept.iter().find(|(k, _)| k.to_string_lossy().eq_ignore_ascii_case(name)).map(|(_, v)| v.clone())) {
                Some(home) => match std::fs::read_to_string(home.join("config.toml")) {
                    Ok(text) => mcp_server_names(&text)?,
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
                    Err(e) => return Err(format!("the Codex configuration {} could not be read ({e}), so its MCP servers cannot be switched off for a session", home.join("config.toml").display())),
                },
                None => Vec::new(),
            }
        } else {
            Vec::new()
        };
        let access = self.tools.as_ref().and_then(|t| t.access_for(spec));
        let mut command = Command::new(&self.options.program);
        let mut args = arguments(&self.options, &configured);
        if let Some(access) = &access {
            args.extend(mcp_server_overrides(&access.mcp_config));
        }
        command.args(&args).current_dir(&spec.cwd).env_clear();
        command.envs(environment.kept.iter().map(|(k, v)| (k, v)));
        if let Some(access) = &access {
            command.envs(access.env.iter().map(|(k, v)| (k, v)));
        }
        let release = access.map(|a| a.release);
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
            state: Mutex::new(State::default()),
            next_id: AtomicU64::new(1),
            to_pump: Mutex::new(to_pump.clone()),
            release: Mutex::new(release),
        });
        let tail = Arc::new(Mutex::new(Vec::<u8>::new()));
        let tail_done = Arc::new(AtomicBool::new(false));
        let threads = (|| {
            spawn_thread("codex-stdin", move || write_loop(stdin, jobs))?;
            spawn_thread("codex-stdout", move || read_loop(stdout, to_pump))?;
            let (stderr_tail, stderr_done) = (tail.clone(), tail_done.clone());
            spawn_thread("codex-stderr", move || keep_tail(stderr, stderr_tail, stderr_done))
        })();
        let backend = CodexBackend { shared: shared.clone() };
        if let Err(e) = threads {
            backend.stop();
            reap(&shared);
            return Err(e);
        }

        let mut hello = Handshake { shared: shared.clone(), from_reader, framer: LineFramer::new(), held: Vec::new(), limit: self.options.handshake_timeout, tail: tail.clone() };
        let thread_id = match self.handshake(&mut hello, spec, known_thread, record.as_ref(), instructions.as_deref()) {
            Ok(id) => id,
            Err(e) => {
                backend.stop();
                reap(&shared);
                return Err(e);
            }
        };
        lock(&shared.state).thread_id = Some(thread_id);
        let Handshake { from_reader, framer, held, .. } = hello;
        let for_reap = shared.clone();
        let started = spawn_thread("codex-events", move || pump(from_reader, framer, held, shared, sink, tail, tail_done));
        if let Err(e) = started {
            backend.stop();
            reap(&for_reap);
            return Err(e);
        }
        Ok(Arc::new(backend))
    }
}

impl CodexFactory {
    fn spawn_error(&self, e: &std::io::Error) -> String {
        let program = self.options.program.display().to_string();
        if e.kind() == std::io::ErrorKind::NotFound {
            format!("could not start {program:?}: it was not found (is the Codex CLI installed, and is it on the PATH?)")
        } else {
            format!("could not start {program:?}: {e}")
        }
    }

    /// `initialize`, `initialized`, the model, and the thread: the new one or the one the record names.
    fn handshake(&self, hello: &mut Handshake, spec: &StartSpec, known_thread: Option<String>, record: Option<&ThreadRecord>, instructions: Option<&str>) -> Result<String, String> {
        hello.call("initialize", |id| protocol::initialize(id))?;
        hello.shared.write(protocol::notification("initialized"), Some(CONTROL_WAIT)).map_err(|e| hello.explain(e))?;
        // the session's own model (an agent's, ADR 0021) before the factory's, and that one before the account's default
        let model = match spec.model.as_ref().or(self.options.model.as_ref()) {
            Some(model) => model.clone(),
            None => {
                let models = hello.call("model/list", |id| protocol::request(id, "model/list", json!({})))?;
                default_model(&models).ok_or("the server lists no model this account can use (`model/list` is empty): sign in with the Codex CLI, or name a model")?
            }
        };
        let mut settings = json!({"cwd": spec.cwd, "model": model, "approvalPolicy": self.options.approvals.policy(), "sandbox": self.options.sandbox.word()});
        if let Some(instructions) = instructions {
            settings["developerInstructions"] = json!(instructions);
        }
        if let Some(thread_id) = known_thread {
            let mut params = settings.clone();
            params["threadId"] = json!(thread_id);
            match hello.call("thread/resume", |id| protocol::request(id, "thread/resume", params.clone())) {
                Ok(_) => return Ok(thread_id),
                Err(e) if spec.had_messages => return Err(format!("the Codex server could not continue the conversation of session {:?}: {e}", spec.session_id)),
                // nothing was said in the session: a thread with nothing in it that the server no longer has is made again
                Err(_) => {}
            }
        }
        let started = hello.call("thread/start", |id| protocol::request(id, "thread/start", settings.clone()))?;
        let thread_id = started.pointer("/thread/id").and_then(Value::as_str).ok_or("`thread/start` answered without a thread id")?.to_string();
        if let Some(record) = record {
            record.put(&spec.session_id, &thread_id)?;
        }
        Ok(thread_id)
    }
}

/// The model `model/list` offers as this account's default, else the first one that is not hidden.
pub fn default_model(listed: &Value) -> Option<String> {
    let models = listed.get("data")?.as_array()?;
    let usable = |m: &&Value| !m.get("hidden").and_then(Value::as_bool).unwrap_or(false);
    let pick = models.iter().filter(usable).find(|m| m.get("isDefault").and_then(Value::as_bool).unwrap_or(false)).or_else(|| models.iter().find(usable))?;
    pick.get("model").or_else(|| pick.get("id")).and_then(Value::as_str).map(str::to_string)
}

/// The start's own reading of the server's output, until the thread is known and the pump takes over.
struct Handshake {
    shared: Arc<Shared>,
    from_reader: mpsc::Receiver<Msg>,
    framer: LineFramer,
    /// What the server said that is not the answer being waited for (a notification at start-up), for the pump to see in order.
    held: Vec<Message>,
    limit: Duration,
    tail: Arc<Mutex<Vec<u8>>>,
}

impl Handshake {
    /// A write that failed because the process is gone says what the process said as it went: a process that ends at start has
    /// usually printed why, and the write can fail before its words are read.
    fn explain(&self, why: String) -> String {
        let deadline = Instant::now() + Duration::from_millis(500);
        while lock(&self.tail).is_empty() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        std::thread::sleep(Duration::from_millis(50));
        let said = String::from_utf8_lossy(&lock(&self.tail)).to_string();
        let said = clip_end(&plain(said.trim()), 500);
        if said.is_empty() {
            why
        } else {
            format!("{why}; the process said: {said}")
        }
    }

    /// Makes a request and waits for its answer. An error is what the server said, or why there was no answer.
    fn call(&mut self, method: &str, make: impl FnOnce(u64) -> String) -> Result<Value, String> {
        let id = self.shared.next_id.fetch_add(1, Ordering::SeqCst);
        self.shared.write(make(id), Some(CONTROL_WAIT)).map_err(|e| self.explain(e))?;
        let deadline = Instant::now() + self.limit;
        loop {
            let msg = match self.from_reader.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                Ok(msg) => msg,
                Err(RecvTimeoutError::Timeout) => return Err(format!("the Codex server did not answer `{method}` within {} seconds", self.limit.as_secs_f64())),
                Err(RecvTimeoutError::Disconnected) => Msg::Closed,
            };
            match msg {
                Msg::Out(bytes) => {
                    for frame in self.framer.push(&bytes) {
                        match frame {
                            Frame::TooLong { bytes } => return Err(format!("the Codex server printed a line of {bytes} bytes, over the {MAX_LINE_BYTES} a session accepts")),
                            Frame::Line(line) => match classify(&line) {
                                Message::Response { id: got, result } if got == json!(id) => return Ok(result),
                                Message::Error { id: got, message, .. } if got == json!(id) => return Err(format!("the Codex server refused `{method}`: {}", clip(&plain(&message), 500))),
                                other => self.held.push(other),
                            },
                        }
                    }
                }
                Msg::Closed => {
                    std::thread::sleep(Duration::from_millis(100));
                    let said = String::from_utf8_lossy(&lock(&self.tail)).to_string();
                    let said = clip_end(&plain(said.trim()), 500);
                    return Err(if said.is_empty() { format!("the Codex process ended before it answered `{method}`") } else { format!("the Codex process ended before it answered `{method}`: {said}") });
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

// ---- the running backend ------------------------------------------------------------------------------------------

struct WriteJob {
    line: String,
    done: Option<Sender<Result<(), String>>>,
}

struct Proc {
    tree: ProcessTree,
    child: Child,
}

/// What this host asked of the server and is waiting to hear about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sent {
    Turn,
    Interrupt,
}

/// An approval the server asked for and that waits for an answer.
struct Pending {
    /// The server's own id for its request: the answer is addressed to it.
    rpc_id: Value,
    method: String,
    /// The item (the command or the file change) the request is about, when the request names one.
    item_id: Option<String>,
}

#[derive(Default)]
struct State {
    thread_id: Option<String>,
    /// The turn that runs, once the server has said its id.
    turn_id: Option<String>,
    /// An interrupt asked for before the id of the turn was known: sent when it is.
    interrupt_when_known: bool,
    /// Requests of this host not yet answered, by id.
    sent: HashMap<u64, Sent>,
    /// The approvals of the server, by the id this backend gave them (the supervisor's request id).
    pending: HashMap<String, Pending>,
    /// The one the supervisor has been told of (its log holds one at a time), and those that wait their turn.
    announced: Option<String>,
    queued: VecDeque<(String, String, Option<String>)>,
    /// What was declined this turn because this backend does not handle it, for the words that end the turn.
    declined: Vec<String>,
    /// The commands and file changes the server has begun this turn and not ended (`item/started`, `item/completed`), and which
    /// of them the owner allowed. An item allowed and never ended is said when the turn ends: the server answers an allowed
    /// command it could not start with nothing at all (work order 76d12400).
    started: HashSet<String>,
    allowed: HashSet<String>,
}

impl State {
    fn clear_turn(&mut self) {
        self.turn_id = None;
        self.interrupt_when_known = false;
        self.pending.clear();
        self.announced = None;
        self.queued.clear();
        self.declined.clear();
        self.started.clear();
        self.allowed.clear();
    }
}

struct Shared {
    /// Set when this host ended the process (a stop, or a failure it has reported): its end is then not a failure.
    stopping: AtomicBool,
    proc: Mutex<Option<Proc>>,
    writer: Mutex<Option<Sender<WriteJob>>>,
    state: Mutex<State>,
    next_id: AtomicU64,
    to_pump: Mutex<Sender<Msg>>,
    release: Mutex<Option<Box<dyn Fn() + Send + Sync>>>,
}

impl Shared {
    fn kill(&self) {
        if let Some(p) = lock(&self.proc).as_mut() {
            p.tree.kill();
            let _ = p.child.kill();
        }
        if let Some(release) = lock(&self.release).take() {
            release();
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

pub struct CodexBackend {
    shared: Arc<Shared>,
}

impl SessionBackend for CodexBackend {
    fn send(&self, text: &str) -> Result<(), String> {
        let (id, thread_id) = {
            let mut state = lock(&self.shared.state);
            let thread_id = state.thread_id.clone().ok_or("the session has no thread")?;
            let id = self.shared.next_id.fetch_add(1, Ordering::SeqCst);
            state.sent.insert(id, Sent::Turn);
            (id, thread_id)
        };
        let written = self.shared.write(protocol::user_turn(id, &thread_id, text), None);
        if written.is_err() {
            // a turn that was never written is not one the server owes an answer to: an interrupt must not wait for it
            lock(&self.shared.state).sent.remove(&id);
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
            let pending = state.pending.remove(request_id).ok_or_else(|| format!("no request {request_id:?} is waiting"))?;
            if let (true, Some(item)) = (allow, &pending.item_id) {
                state.allowed.insert(item.clone());
            }
            pending
        };
        debug_assert!(matches!(pending.method.as_str(), "item/commandExecution/requestApproval" | "item/fileChange/requestApproval"));
        if let Err(e) = self.shared.write(protocol::result(&pending.rpc_id, protocol::approval_answer(allow)), Some(CONTROL_WAIT)) {
            // an answer that was never written allowed nothing
            if let Some(item) = &pending.item_id {
                lock(&self.shared.state).allowed.remove(item);
            }
            return Err(e);
        }
        // the next request, if the server made one while this was waiting, is put to the owner now
        let _ = lock(&self.shared.to_pump).send(Msg::Promote);
        Ok(())
    }

    fn interrupt(&self) -> Result<(), String> {
        if self.shared.stopping.load(Ordering::SeqCst) {
            return Err("the session's process has ended".to_string());
        }
        let (id, thread_id, turn_id) = {
            let mut state = lock(&self.shared.state);
            let thread_id = state.thread_id.clone().ok_or("the session has no thread")?;
            let Some(turn_id) = state.turn_id.clone() else {
                if state.sent.values().any(|s| *s == Sent::Turn) {
                    // the turn was asked for and the server has not said its id yet: the interrupt follows its answer
                    state.interrupt_when_known = true;
                    return Ok(());
                }
                return Err("no turn is running".to_string());
            };
            let id = self.shared.next_id.fetch_add(1, Ordering::SeqCst);
            state.sent.insert(id, Sent::Interrupt);
            (id, thread_id, turn_id)
        };
        self.shared.write(protocol::interrupt_turn(id, &thread_id, &turn_id), Some(CONTROL_WAIT))
    }

    fn stop(&self) {
        self.shared.stopping.store(true, Ordering::SeqCst);
        self.shared.kill();
        lock(&self.shared.writer).take();
    }
}

impl Drop for CodexBackend {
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
            Frame::TooLong { bytes } => self.fail(format!("the Codex server printed a line of {bytes} bytes, over the {MAX_LINE_BYTES} a session accepts")),
            Frame::Line(line) => self.message(classify(&line)),
        }
    }

    fn promote(&mut self) {
        let next = {
            let mut state = lock(&self.shared.state);
            let state = &mut *state;
            put_forward(&mut state.announced, &mut state.queued, None)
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
            Message::Unreadable { why } => log::debug!("the Codex backend ignored a line: {why}"),
        }
    }

    fn notification(&mut self, method: &str, params: &Value) {
        match method {
            "item/agentMessage/delta" => {
                if let Some(text) = protocol::text_of_delta(params) {
                    if let Some(text) = self.batcher.push(text, Instant::now()) {
                        self.say(BackendEvent::Text(text));
                    }
                }
            }
            "turn/started" => {
                if let Some(id) = params.pointer("/turn/id").and_then(Value::as_str) {
                    self.learn_turn(id);
                }
            }
            "item/started" | "item/completed" => {
                if let Some(id) = protocol::item_of(params) {
                    let mut state = lock(&self.shared.state);
                    if method == "item/started" {
                        state.started.insert(id);
                    } else {
                        state.started.remove(&id);
                        state.allowed.remove(&id);
                    }
                }
            }
            "turn/completed" => {
                self.flush_text();
                let (ok, reason) = protocol::turn_end(params);
                // the server's words are the log's to keep, with a key in them masked and bounded, as the words of a failed start are
                let reason = reason.map(|r| clip(&plain(&r), 1000));
                let (declined, unfinished) = {
                    let mut state = lock(&self.shared.state);
                    let declined = std::mem::take(&mut state.declined);
                    let unfinished = state.allowed.intersection(&state.started).count();
                    state.clear_turn();
                    (declined, unfinished)
                };
                let mut parts: Vec<String> = reason.into_iter().collect();
                if !declined.is_empty() {
                    parts.push(declined_words(&declined));
                }
                // The UI shows the words of a turn that did not go well and none of one that did, so an allowed command that never
                // reported an end makes the turn one that did not.
                let ok = ok && unfinished == 0;
                if unfinished > 0 {
                    parts.push(unfinished_words(unfinished));
                }
                let reason = if parts.is_empty() { None } else { Some(parts.join("; ")) };
                if let Some(usage) = crate::supervisor::usage::usage_of(params) {
                    self.say(BackendEvent::UsageReported(usage));
                }
                self.say(BackendEvent::TurnEnded { ok, reason });
            }
            "serverRequest/resolved" => {
                // The server took a request back (the turn was interrupted, or it was settled some other way): one that was put to
                // the owner is withdrawn in the log, and one that waited behind it is put forward.
                let key = params.get("requestId").map(request_key);
                if let Some(key) = key {
                    let was_announced = {
                        let mut state = lock(&self.shared.state);
                        let was_announced = state.announced.as_deref() == Some(key.as_str());
                        state.pending.remove(&key);
                        state.queued.retain(|(id, _, _)| *id != key);
                        if was_announced {
                            state.announced = None;
                        }
                        was_announced
                    };
                    if was_announced {
                        self.say(BackendEvent::ApprovalWithdrawn { request_id: key });
                        self.promote();
                    }
                }
            }
            _ => {}
        }
    }

    fn learn_turn(&mut self, turn_id: &str) {
        let interrupt = {
            let mut state = lock(&self.shared.state);
            state.turn_id = Some(turn_id.to_string());
            if std::mem::take(&mut state.interrupt_when_known) {
                let thread_id = state.thread_id.clone();
                let id = self.shared.next_id.fetch_add(1, Ordering::SeqCst);
                state.sent.insert(id, Sent::Interrupt);
                thread_id.map(|t| protocol::interrupt_turn(id, &t, turn_id))
            } else {
                None
            }
        };
        if let Some(line) = interrupt {
            self.shared.write_later(line);
        }
    }

    fn request(&mut self, rpc_id: Value, method: &str, params: &Value) {
        match protocol::asked(method, params) {
            Asked::Unhandled { what } => {
                let line = match protocol::decline(method) {
                    Some(answer) => protocol::result(&rpc_id, answer),
                    None => protocol::error(&rpc_id, protocol::METHOD_NOT_FOUND, &format!("this host does not handle {method}")),
                };
                self.shared.write_later(line);
                lock(&self.shared.state).declined.push(what);
            }
            asked => {
                let tool = asked.tool().unwrap_or("Bash").to_string();
                let detail = summarize_tool_input(params);
                let key = request_key(&rpc_id);
                let announce = {
                    let mut state = lock(&self.shared.state);
                    let item_id = params.get("itemId").and_then(Value::as_str).map(str::to_string);
                    state.pending.insert(key.clone(), Pending { rpc_id, method: method.to_string(), item_id });
                    let state = &mut *state;
                    put_forward(&mut state.announced, &mut state.queued, Some((key, tool, detail)))
                };
                if let Some((request_id, tool, detail)) = announce {
                    self.flush_text();
                    self.say(BackendEvent::ApprovalRequested { request_id, tool, detail });
                }
            }
        }
    }

    fn response(&mut self, id: &Value, result: &Value) {
        let Some(sent) = id.as_u64().and_then(|i| lock(&self.shared.state).sent.remove(&i)) else { return };
        if sent == Sent::Turn {
            if let Some(turn_id) = result.pointer("/turn/id").and_then(Value::as_str) {
                self.learn_turn(turn_id);
            }
        }
    }

    fn error(&mut self, id: &Value, code: i64, message: &str) {
        let Some(sent) = id.as_u64().and_then(|i| lock(&self.shared.state).sent.remove(&i)) else { return };
        match sent {
            // a turn the server would not start never ends by itself: its end is said here, with the server's words
            Sent::Turn => {
                self.flush_text();
                lock(&self.shared.state).clear_turn();
                self.say(BackendEvent::TurnEnded { ok: false, reason: Some(format!("the Codex server would not start the turn ({code}): {}", clip(&plain(message), 500))) });
            }
            // an interrupt of a turn that has ended is not a failure
            Sent::Interrupt => log::debug!("the Codex server refused an interrupt ({code}): {message}"),
        }
    }
}

/// The key this backend gives a server request: the supervisor's request id. The server's own id is a number or a string, and
/// is kept to answer by.
fn request_key(id: &Value) -> String {
    match id {
        Value::String(s) => format!("codex-{s}"),
        other => format!("codex-{other}"),
    }
}

/// What is said when the turn ends and a command or file change the owner allowed never reported its end.
fn unfinished_words(n: usize) -> String {
    let what = if n == 1 { "an item the owner allowed never reported its end".to_string() } else { format!("{n} items the owner allowed never reported their end") };
    format!("{what}, so the command or change may not have run (the Codex server said nothing more of it; read the agent's own words above)")
}

fn declined_words(declined: &[String]) -> String {
    let mut distinct: Vec<&str> = Vec::new();
    for what in declined {
        if !distinct.contains(&what.as_str()) {
            distinct.push(what);
        }
    }
    format!("this backend declined {} request(s) it does not handle: {}", declined.len(), distinct.join("; "))
}

fn pump(from_reader: mpsc::Receiver<Msg>, framer: LineFramer, held: Vec<Message>, shared: Arc<Shared>, sink: BackendSink, tail: Arc<Mutex<Vec<u8>>>, tail_done: Arc<AtomicBool>) {
    let mut pump = Pump { shared: shared.clone(), sink, batcher: TextBatcher::new(), reported: false };
    let mut framer = framer;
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
                    let reason = if said.is_empty() { format!("codex ended without being asked ({how})") } else { format!("codex ended without being asked ({how}): {said}") };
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

#[cfg(test)]
mod tests {
    use super::*;

    fn handshake_over_a_gone_process(said: &str) -> Handshake {
        let (to_pump, from_reader) = mpsc::channel();
        let shared = Arc::new(Shared {
            stopping: AtomicBool::new(false),
            proc: Mutex::new(None),
            // no writer: the write to the process fails at once, as a write to a process that has gone does
            writer: Mutex::new(None),
            state: Mutex::new(State::default()),
            next_id: AtomicU64::new(1),
            to_pump: Mutex::new(to_pump),
            release: Mutex::new(None),
        });
        Handshake { shared, from_reader, framer: LineFramer::new(), held: Vec::new(), limit: Duration::from_secs(1), tail: Arc::new(Mutex::new(said.as_bytes().to_vec())) }
    }

    /// The write of a start-up request can fail before its process's words are read (it does on Linux, where the write to a process that
    /// has gone fails at once). The start must then still say what the process printed. No end-to-end test reaches this path on any machine
    /// (the stand-in's write always lands in the pipe before it exits), so it is held here.
    #[test]
    fn a_write_that_fails_at_start_still_says_what_the_process_printed() {
        let mut hello = handshake_over_a_gone_process("fake codex: cannot start\n");
        let err = hello.call("initialize", |id| format!("{{\"id\":{id}}}")).unwrap_err();
        assert!(err.contains("the session's process has ended"), "why the write failed: {err}");
        assert!(err.contains("fake codex: cannot start"), "what the process printed: {err}");
    }

    #[test]
    fn a_write_that_fails_at_start_with_nothing_printed_says_only_why_it_failed() {
        let mut hello = handshake_over_a_gone_process("");
        let err = hello.call("initialize", |id| format!("{{\"id\":{id}}}")).unwrap_err();
        assert_eq!(err, "the session's process has ended");
    }

    /// `answer_approval` clears the announced request, waits for the answer to be written, and only then asks for the next to be put
    /// forward. A request the server makes inside that gap joins the queue behind the one waiting, and the one waiting is put forward;
    /// when the promotion is then handled nothing more is announced: two would be out, and the first could never be answered.
    #[test]
    fn a_request_that_arrives_between_an_answer_and_the_promotion_it_sends_is_not_followed_by_a_second_announcement() {
        let seen: Arc<Mutex<Vec<BackendEvent>>> = Arc::new(Mutex::new(Vec::new()));
        let kept = seen.clone();
        let sink: BackendSink = Arc::new(move |event| kept.lock().unwrap().push(event));
        let (to_pump, _held) = mpsc::channel();
        let shared = Arc::new(Shared {
            stopping: AtomicBool::new(false),
            proc: Mutex::new(None),
            writer: Mutex::new(None),
            state: Mutex::new(State::default()),
            next_id: AtomicU64::new(1),
            to_pump: Mutex::new(to_pump),
            release: Mutex::new(None),
        });
        {
            // B waits behind A, and A has just been answered: nothing is announced, and the promotion has not been handled yet
            let mut state = lock(&shared.state);
            state.queued.push_back(("codex-20".to_string(), "Bash".to_string(), None));
            state.pending.insert("codex-20".to_string(), Pending { rpc_id: json!(20), method: "item/commandExecution/requestApproval".to_string(), item_id: None });
        }
        let mut pump = Pump { shared: shared.clone(), sink, batcher: TextBatcher::new(), reported: false };
        pump.request(json!(30), "item/commandExecution/requestApproval", &json!({}));
        pump.promote();
        let asked: Vec<String> = seen
            .lock()
            .unwrap()
            .iter()
            .filter_map(|event| match event {
                BackendEvent::ApprovalRequested { request_id, .. } => Some(request_id.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(asked, vec!["codex-20".to_string()], "only one is out, and it is the one that was waiting; the one that arrived stays behind it");
        assert_eq!(lock(&shared.state).announced.as_deref(), Some("codex-20"));
    }

    /// The same gap, seen from the order: B waited behind A, A was answered, and C arrives before the promotion is handled. B was made
    /// first, so B is the one put to the owner (ADR 0020 decision 8: the next, not the newest). Found when main's CI showed the second
    /// request of three as the third.
    #[test]
    fn a_request_that_arrives_after_an_answer_waits_behind_one_already_queued() {
        let seen: Arc<Mutex<Vec<BackendEvent>>> = Arc::new(Mutex::new(Vec::new()));
        let kept = seen.clone();
        let sink: BackendSink = Arc::new(move |event| kept.lock().unwrap().push(event));
        let (to_pump, _held) = mpsc::channel();
        let shared = Arc::new(Shared {
            stopping: AtomicBool::new(false),
            proc: Mutex::new(None),
            writer: Mutex::new(None),
            state: Mutex::new(State::default()),
            next_id: AtomicU64::new(1),
            to_pump: Mutex::new(to_pump),
            release: Mutex::new(None),
        });
        {
            let mut state = lock(&shared.state);
            state.queued.push_back(("codex-20".to_string(), "Edit".to_string(), None));
            state.pending.insert("codex-20".to_string(), Pending { rpc_id: json!(20), method: "item/fileChange/requestApproval".to_string(), item_id: None });
        }
        let mut pump = Pump { shared: shared.clone(), sink, batcher: TextBatcher::new(), reported: false };
        pump.request(json!(30), "item/commandExecution/requestApproval", &json!({}));
        pump.promote();
        let asked: Vec<String> = seen
            .lock()
            .unwrap()
            .iter()
            .filter_map(|event| match event {
                BackendEvent::ApprovalRequested { request_id, .. } => Some(request_id.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(asked, vec!["codex-20".to_string()], "the one made first is out; the one that arrived waits behind it");
        let state = lock(&shared.state);
        assert_eq!(state.announced.as_deref(), Some("codex-20"));
        assert_eq!(state.queued.iter().map(|(id, _, _)| id.as_str()).collect::<Vec<_>>(), vec!["codex-30"]);
    }
}

