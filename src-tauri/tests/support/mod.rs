//! Shared by the Claude backend's tests: a directory that did not exist a moment ago, the stand-in `claude`, and a way
//! to ask whether a process is still there.
#![allow(dead_code)]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

static NEXT: AtomicU32 = AtomicU32::new(0);

pub struct Dir(pub PathBuf);

impl Dir {
    /// Made exclusively: a process id is reused by Windows, and a directory an earlier process left with the same id must
    /// never be taken for a new one.
    pub fn new() -> Dir {
        loop {
            let n = NEXT.fetch_add(1, Ordering::SeqCst);
            let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
            let path = std::env::temp_dir().join(format!("dc-claude-{}-{}-{}", std::process::id(), stamp, n));
            match std::fs::create_dir(&path) {
                Ok(()) => return Dir(path),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("cannot make a test directory: {e}"),
            }
        }
    }
    pub fn path(&self) -> &Path {
        &self.0
    }
    pub fn text(&self) -> String {
        self.0.to_string_lossy().replace('\\', "/")
    }
    pub fn log(&self) -> PathBuf {
        self.0.join("sessions.db")
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        for _ in 0..60 {
            if std::fs::remove_dir_all(&self.0).is_ok() || !self.0.exists() {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        eprintln!("test directory left behind: {}", self.0.display());
    }
}

/// The stand-in `agy acp` server (`examples/fake_agy.rs`).
pub fn fake_agy() -> PathBuf {
    static PATH: OnceLock<PathBuf> = OnceLock::new();
    PATH.get_or_init(|| example("fake_agy")).clone()
}

/// The stand-in `codex app-server` (`examples/fake_codex.rs`).
pub fn fake_codex() -> PathBuf {
    static PATH: OnceLock<PathBuf> = OnceLock::new();
    PATH.get_or_init(|| example("fake_codex")).clone()
}

/// The stand-in `claude` (`examples/fake_claude.rs`).
pub fn fake_claude() -> PathBuf {
    static PATH: OnceLock<PathBuf> = OnceLock::new();
    PATH.get_or_init(|| example("fake_claude")).clone()
}

/// The stand-in `grok agent stdio` (`examples/fake_grok.rs`).
pub fn fake_grok() -> PathBuf {
    static PATH: OnceLock<PathBuf> = OnceLock::new();
    PATH.get_or_init(|| example("fake_grok")).clone()
}

/// An example program of this crate, built when a test first asks for it (`cargo test --test x` does not build examples)
/// and found by asking cargo where it put it: where the test program itself is, relative to the target folder, is not the
/// same in every version of cargo.
pub fn example(name: &str) -> PathBuf {
    let exe = std::env::current_exe().expect("the test's own path");
    let release = exe.components().any(|c| c.as_os_str() == "release");
    let mut build = std::process::Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".to_string()));
    build.args(["build", "--example", name, "--message-format=json", "--manifest-path"]).arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml"));
    if release {
        build.arg("--release");
    }
    let out = build.output().expect("cargo can be run");
    assert!(out.status.success(), "the example {name} did not build: {}", String::from_utf8_lossy(&out.stderr));
    let path = String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .filter(|v| v["reason"] == "compiler-artifact" && v["target"]["name"] == name && v["target"]["kind"].to_string().contains("example"))
        .filter_map(|v| v["executable"].as_str().map(PathBuf::from))
        .next_back()
        .unwrap_or_else(|| panic!("cargo did not say where it put the example {name}"));
    assert!(path.exists(), "{} is not there", path.display());
    path
}

pub fn process_alive(pid: u32) -> bool {
    #[cfg(windows)]
    {
        let out = std::process::Command::new("tasklist").args(["/FI", &format!("PID eq {pid}"), "/NH", "/FO", "CSV"]).output().expect("tasklist runs");
        String::from_utf8_lossy(&out.stdout).contains(&format!("\"{pid}\""))
    }
    #[cfg(unix)]
    {
        std::process::Command::new("kill").args(["-0", &pid.to_string()]).stderr(std::process::Stdio::null()).status().map(|s| s.success()).unwrap_or(false)
    }
}

pub fn wait_until(what: &str, limit: Duration, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + limit;
    while !done() {
        assert!(Instant::now() < deadline, "{what}: it did not happen within {limit:?}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

pub fn wait_gone(pid: u32) {
    wait_until(&format!("process {pid} to be gone"), Duration::from_secs(10), || !process_alive(pid));
}

// ---- a supervisor over a Claude backend, reached through the JSON loopback ----------------------------------------

use std::sync::atomic::AtomicU64;
use std::sync::Arc;

use dream_command_lib::supervisor::approval::ApprovalGate;
use dream_command_lib::supervisor::backend::BackendFactory;
use dream_command_lib::supervisor::claude::{ClaudeFactory, ClaudeOptions};
use dream_command_lib::supervisor::protocol::{Event, EventKind, Outcome, RejectCode, Response, SessionState, SessionSummary};
use dream_command_lib::supervisor::{system_clock, Loopback, Supervisor};
use serde_json::{json, Value};

pub const WAIT: Duration = Duration::from_secs(20);
/// The longest a call into the supervisor may take in these tests: the slowest honest one (a message the stand-in reads after
/// seven seconds) is a good deal shorter.
pub const CALL_LIMIT: Duration = Duration::from_secs(45);

pub struct Rig {
    pub sup: Supervisor,
    pub lb: Loopback,
    ids: AtomicU64,
    pub work: PathBuf,
    /// Last, so that it is dropped last: the log and the working folder are in use until the supervisor and its processes are gone.
    pub dir: Dir,
}

impl Rig {
    pub fn with(options: ClaudeOptions) -> Rig {
        Rig::build(options, false, None)
    }

    /// As `with`, with the approval gate deciding every request (ADR 0007 and 0019).
    pub fn with_gate(options: ClaudeOptions, gate: Arc<dyn ApprovalGate>) -> Rig {
        Rig::build(options, false, Some(gate))
    }

    /// As `with`, with the session folder on the owner's list of trusted folders.
    pub fn with_trusted_work(options: ClaudeOptions) -> Rig {
        Rig::build(options, true, None)
    }

    fn build(mut options: ClaudeOptions, trust_work: bool, gate: Option<Arc<dyn ApprovalGate>>) -> Rig {
        let dir = Dir::new();
        let work = dir.path().join("work");
        std::fs::create_dir(&work).unwrap();
        if trust_work {
            options.trusted_folders.push(work.clone());
        }
        Rig::over(dir, work, Arc::new(ClaudeFactory::new(options)), gate)
    }

    /// A supervisor over any backend's factory, in a new folder with a `work` folder in it.
    pub fn with_factory(factory: Arc<dyn BackendFactory>, gate: Option<Arc<dyn ApprovalGate>>) -> Rig {
        let dir = Dir::new();
        let work = dir.path().join("work");
        std::fs::create_dir(&work).unwrap();
        Rig::over(dir, work, factory, gate)
    }

    fn over(dir: Dir, work: PathBuf, factory: Arc<dyn BackendFactory>, gate: Option<Arc<dyn ApprovalGate>>) -> Rig {
        let sup = match gate {
            Some(gate) => Supervisor::open_with_gate(&dir.log(), factory, system_clock(), gate).unwrap(),
            None => Supervisor::open(&dir.log(), factory, system_clock()).unwrap(),
        };
        let lb = Loopback::new(&sup);
        Rig { sup, lb, ids: AtomicU64::new(1), work, dir }
    }

    pub fn work_text(&self) -> String {
        self.work.to_string_lossy().replace('\\', "/")
    }

    pub fn call(&self, command: Value) -> Response {
        let id = self.ids.fetch_add(1, Ordering::SeqCst);
        let request = json!({"v": 1, "id": id, "command": command}).to_string();
        // in a thread and waited for with a limit: a backend that stalls (a writer that never finishes, a process that never
        // answers) must fail the test that called, and not hang the run
        let supervisor = self.sup.clone();
        let asked = request.clone();
        let reply = in_thread(move || supervisor.handle_json(&asked));
        let text = within(&reply, CALL_LIMIT, &format!("the supervisor's answer to {request}"));
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("the reply is not a response: {e}: {text}"))
    }

    pub fn ok(&self, command: Value) -> Vec<Event> {
        match self.call(command.clone()).outcome {
            Outcome::Ok { events } => events,
            other => panic!("{command} was not accepted: {other:?}"),
        }
    }

    pub fn refused(&self, command: Value) -> (RejectCode, String) {
        match self.call(command.clone()).outcome {
            Outcome::Rejected { code, message } => (code, message),
            other => panic!("{command} was not refused: {other:?}"),
        }
    }

    pub fn start(&self, id: &str) {
        self.start_as(id, "claude");
    }

    pub fn start_as(&self, id: &str, backend: &str) {
        self.ok(json!({"type": "start_session", "session_id": id, "backend": backend, "cwd": self.work_text()}));
    }

    pub fn send_raw(&self, id: &str, text: &str) -> Outcome {
        self.call(json!({"type": "send_message", "session_id": id, "from": "owner", "text": text})).outcome
    }

    pub fn log(&self, id: &str) -> Vec<Event> {
        self.ok(json!({"type": "replay", "session_id": id, "after_seq": 0}))
    }

    pub fn state(&self, id: &str) -> Option<SessionState> {
        match self.call(json!({"type": "list_sessions"})).outcome {
            Outcome::Sessions { sessions } => sessions.into_iter().find(|s: &SessionSummary| s.session_id == id).map(|s| s.state),
            other => panic!("{other:?}"),
        }
    }

    pub fn wait_log(&self, id: &str, what: &str, limit: Duration, done: impl Fn(&[Event]) -> bool) -> Vec<Event> {
        let deadline = Instant::now() + limit;
        loop {
            let log = self.log(id);
            if done(&log) {
                return log;
            }
            assert!(Instant::now() < deadline, "{what}: it did not happen; the log is {:?}", types(&log));
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Sends a message and waits (up to `limit`) for the turn it starts to end. Returns the events of that turn, from its message on.
    pub fn turn_within(&self, id: &str, text: &str, limit: Duration) -> Vec<Event> {
        let before = self.log(id).len();
        match self.send_raw(id, text) {
            Outcome::Ok { .. } => {}
            other => panic!("{text:?} was not accepted: {other:?}"),
        }
        let log = self.wait_log(id, &format!("the turn of {text:?} to end"), limit, |l| l[before..].iter().any(|e| matches!(e.kind, EventKind::TurnEnded { .. } | EventKind::BackendFailed { .. })));
        log[before..].to_vec()
    }

    pub fn turn(&self, id: &str, text: &str) -> Vec<Event> {
        self.turn_within(id, text, WAIT)
    }

    pub fn said(&self, id: &str, text: &str) -> String {
        words(&self.turn(id, text))
    }
}

pub fn types(events: &[Event]) -> Vec<String> {
    events.iter().map(|e| serde_json::to_value(&e.kind).unwrap()["type"].as_str().unwrap().to_string()).collect()
}

pub fn words(events: &[Event]) -> String {
    events.iter().filter_map(|e| if let EventKind::AgentText { text } = &e.kind { Some(text.as_str()) } else { None }).collect()
}

pub fn count(events: &[Event], kind: &str) -> usize {
    types(events).iter().filter(|t| *t == kind).count()
}

pub fn pid_in(said: &str, key: &str) -> u32 {
    let at = said.find(key).unwrap_or_else(|| panic!("no {key} in {said:?}")) + key.len();
    said[at..].chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse().unwrap()
}

/// Runs `f` in a thread and hands back where its result will arrive. With `within`, a call that never returns is a test
/// that fails with a message, and not one that hangs the run.
pub fn in_thread<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> std::sync::mpsc::Receiver<T> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(f());
    });
    rx
}

pub fn within<T>(rx: &std::sync::mpsc::Receiver<T>, limit: Duration, what: &str) -> T {
    match rx.recv_timeout(limit) {
        Ok(value) => value,
        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => panic!("{what}: it did not finish within {limit:?}"),
        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => panic!("{what}: the thread that was to do it ended without a result (it panicked: its own message is above)"),
    }
}

/// The stand-in MCP server of `examples/fake_mcp_server.rs`, built once for the test run (a test binary does not build the
/// examples of its own package), as the path of its program.
pub fn fake_mcp_server() -> String {
    static BUILT: OnceLock<PathBuf> = OnceLock::new();
    BUILT
        .get_or_init(|| {
            let status = std::process::Command::new(env!("CARGO"))
                .args(["build", "--example", "fake_mcp_server"])
                .current_dir(env!("CARGO_MANIFEST_DIR"))
                .status()
                .expect("cargo can be run");
            assert!(status.success(), "the stand-in server could not be built");
            let target = std::env::current_exe().unwrap().parent().unwrap().parent().unwrap().to_path_buf(); // target/debug
            target.join("examples").join(if cfg!(windows) { "fake_mcp_server.exe" } else { "fake_mcp_server" })
        })
        .to_string_lossy()
        .to_string()
}
