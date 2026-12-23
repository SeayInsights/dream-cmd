// The session supervisor (ADR 0005, ADR 0006): it owns sessions, takes commands and gives events, and everything it
// does is in the log. These tests talk to it only through the loopback transport, which passes JSON text and nothing
// else, so a Rust-internal type cannot leak across the boundary unnoticed. The backend is a scripted stand-in; the log
// is a real SQLite file.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use dream_command_lib::supervisor::backend::{BackendEvent, BackendFactory, BackendSink, GateLimit, SessionBackend, StartSpec};
use dream_command_lib::supervisor::usage::{TurnUsage, UsageReport, UsageReporter};
use dream_command_lib::supervisor::router::RouterFactory;
use dream_command_lib::supervisor::event_log::EventLog;
use dream_command_lib::supervisor::protocol::{Event, EventKind, Outcome, RejectCode, Response, SessionState, SessionSummary};
use dream_command_lib::supervisor::{Loopback, Supervisor};
use rusqlite::Connection;
use serde_json::{json, Value};

static NEXT: AtomicU32 = AtomicU32::new(0);

struct Dir(PathBuf);

impl Dir {
    /// A directory that did not exist a moment ago. The name carries the process id, the time and a count, and the directory
    /// is made exclusively: a process id is reused by Windows, and a directory left by an earlier process with the same id must
    /// never be taken for a new one (it would hold that run's database).
    fn new() -> Dir {
        loop {
            let n = NEXT.fetch_add(1, Ordering::SeqCst);
            let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
            let path = std::env::temp_dir().join(format!("dc-supervisor-{}-{}-{}", std::process::id(), stamp, n));
            match std::fs::create_dir(&path) {
                Ok(()) => return Dir(path),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("cannot make a test directory: {e}"),
            }
        }
    }
    fn file(&self) -> PathBuf {
        self.0.join("sessions.db")
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        // Windows keeps a file open until its last handle is gone, which can be a moment after the owner is dropped
        for _ in 0..40 {
            if std::fs::remove_dir_all(&self.0).is_ok() || !self.0.exists() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        eprintln!("test directory left behind: {}", self.0.display());
    }
}

/// A door a test holds shut and then opens: something waits at it until it is opened (or thirty seconds pass, so that a
/// broken test fails and does not hang).
#[derive(Default)]
struct Gate {
    open: Mutex<bool>,
    changed: Condvar,
    entered: AtomicBool,
}

impl Gate {
    fn wait(&self) {
        self.entered.store(true, Ordering::SeqCst);
        let deadline = Instant::now() + Duration::from_secs(30);
        let mut open = self.open.lock().unwrap();
        while !*open {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return;
            }
            open = self.changed.wait_timeout(open, left).unwrap().0;
        }
    }
    fn release(&self) {
        *self.open.lock().unwrap() = true;
        self.changed.notify_all();
    }
    fn wait_until_entered(&self) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !self.entered.load(Ordering::SeqCst) {
            assert!(Instant::now() < deadline, "nothing reached the gate");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

/// What the stand-in backends were asked, in one place for all of them.
#[derive(Default)]
struct World {
    started: Mutex<Vec<StartSpec>>,
    /// "send:<text>", "answer:<id>:<allow>", "interrupt", "stop", each with the session.
    calls: Mutex<Vec<(String, String)>>,
    /// The newest sink for each session, and every sink ever given, so a test can speak as a backend.
    sinks: Mutex<HashMap<String, BackendSink>>,
    all_sinks: Mutex<Vec<(String, BackendSink)>>,
    /// When set, the stand-in checks, as it is told a message, that the log already holds it.
    log_path: Mutex<Option<PathBuf>>,
    log_checks: Mutex<Vec<bool>>,
    sync: AtomicBool,
    fail_start: AtomicBool,
    /// When set, the stand-ins fail an interrupt, or an approval's answer, with a reason.
    fail_interrupt: AtomicBool,
    fail_answer: AtomicBool,
    /// A message of "stuck-hard" waits here until the test opens it: stopping the backend does not end it.
    hard_gate: Gate,
    /// When set, every start of a backend waits at this gate until the test opens it.
    start_gate: Mutex<Option<Arc<Gate>>>,
}

impl World {
    fn calls_of(&self, what: &str) -> Vec<String> {
        self.calls.lock().unwrap().iter().filter(|(_, c)| c == what || c.starts_with(&format!("{what}:"))).map(|(s, c)| format!("{s}/{c}")).collect()
    }
    fn count(&self, what: &str) -> usize {
        self.calls_of(what).len()
    }
}

struct Factory(Arc<World>);

struct Fake {
    world: Arc<World>,
    session: String,
    sink: BackendSink,
    /// A message of "stuck" waits here until this backend is stopped, as a real one stuck on its pipe would.
    stuck: Gate,
}

impl Fake {
    fn record(&self, what: &str) {
        self.world.calls.lock().unwrap().push((self.session.clone(), what.to_string()));
    }
    fn respond(&self, events: Vec<BackendEvent>) {
        if events.is_empty() {
            return;
        }
        let sink = self.sink.clone();
        if self.world.sync.load(Ordering::SeqCst) {
            for e in events {
                sink(e);
            }
        } else {
            std::thread::spawn(move || {
                for e in events {
                    sink(e);
                }
            });
        }
    }
}

fn last_kind_in_log(path: &Path, session: &str) -> Option<EventKind> {
    let c = Connection::open(path).ok()?;
    c.busy_timeout(Duration::from_secs(5)).ok()?;
    let text: String = c.query_row("SELECT kind_json FROM events WHERE session_id = ?1 ORDER BY seq DESC LIMIT 1", [session], |r| r.get(0)).ok()?;
    serde_json::from_str(&text).ok()
}

impl SessionBackend for Fake {
    fn send(&self, text: &str) -> Result<(), String> {
        self.record(&format!("send:{text}"));
        if let Some(path) = self.world.log_path.lock().unwrap().clone() {
            let held = matches!(last_kind_in_log(&path, &self.session), Some(EventKind::MessageSent { text: t, .. }) if t == text);
            self.world.log_checks.lock().unwrap().push(held);
        }
        if text == "stuck" {
            self.stuck.wait();
            return Err("the backend was stopped".to_string());
        }
        if text == "stuck-hard" {
            self.world.hard_gate.wait();
            return Err("pipe closed".to_string());
        }
        if text == "longfail" {
            return Err("\u{20ac}".repeat(3000));
        }
        if text == "fail" {
            return Err("the pipe broke".to_string());
        }
        let events = if let Some(tool) = text.strip_prefix("ask:") {
            vec![BackendEvent::Text("working".into()), BackendEvent::ApprovalRequested { request_id: "req-1".into(), tool: tool.into(), detail: None }]
        } else if text == "crash" {
            vec![BackendEvent::Failed("exited with code 1".into())]
        } else if text.starts_with("quiet") {
            vec![]
        } else {
            vec![BackendEvent::Text(format!("echo: {text}")), BackendEvent::TurnEnded { ok: true, reason: None }]
        };
        self.respond(events);
        Ok(())
    }
    fn answer_approval(&self, request_id: &str, allow: bool) -> Result<(), String> {
        self.record(&format!("answer:{request_id}:{allow}"));
        if self.world.fail_answer.load(Ordering::SeqCst) {
            return Err("the answer could not be written".to_string());
        }
        self.respond(vec![BackendEvent::Text(if allow { "approved" } else { "denied" }.into()), BackendEvent::TurnEnded { ok: true, reason: None }]);
        Ok(())
    }
    fn interrupt(&self) -> Result<(), String> {
        self.record("interrupt");
        if self.world.fail_interrupt.load(Ordering::SeqCst) {
            return Err("the interrupt could not be delivered".to_string());
        }
        Ok(())
    }
    fn stop(&self) {
        self.record("stop");
        self.stuck.release();
    }
}

impl BackendFactory for Factory {
    fn start(&self, spec: &StartSpec, sink: BackendSink) -> Result<Arc<dyn SessionBackend>, String> {
        if self.0.fail_start.load(Ordering::SeqCst) || spec.backend == "missing" {
            return Err(format!("no backend called {}", spec.backend));
        }
        self.0.started.lock().unwrap().push(spec.clone());
        self.0.sinks.lock().unwrap().insert(spec.session_id.clone(), sink.clone());
        self.0.all_sinks.lock().unwrap().push((spec.session_id.clone(), sink.clone()));
        let gate = self.0.start_gate.lock().unwrap().take();
        if let Some(gate) = gate {
            gate.wait();
        }
        Ok(Arc::new(Fake { world: self.0.clone(), session: spec.session_id.clone(), sink, stuck: Gate::default() }))
    }
}

struct Rig {
    world: Arc<World>,
    sup: Supervisor,
    lb: Loopback,
    ids: AtomicU64,
    /// Last, so that it is dropped last: the log's files are still open until the supervisor above it is gone.
    dir: Dir,
}

fn clock() -> Arc<dyn Fn() -> u64 + Send + Sync> {
    let n = Arc::new(AtomicU64::new(1000));
    Arc::new(move || n.fetch_add(1, Ordering::SeqCst))
}

impl Rig {
    fn new() -> Rig {
        Rig::with(World::default())
    }
    fn with(world: World) -> Rig {
        let dir = Dir::new();
        let world = Arc::new(world);
        let sup = Supervisor::open(&dir.file(), Arc::new(Factory(world.clone())), clock()).unwrap();
        let lb = Loopback::new(&sup);
        Rig { dir, world, sup, lb, ids: AtomicU64::new(1) }
    }
    /// A new supervisor on the same log, as after the app was closed and opened again.
    fn reopen(&mut self) {
        self.sup.shutdown();
        self.sup = Supervisor::open(&self.dir.file(), Arc::new(Factory(self.world.clone())), clock()).unwrap();
        self.lb = Loopback::new(&self.sup);
    }
    fn call(&self, command: Value) -> Response {
        let id = self.ids.fetch_add(1, Ordering::SeqCst);
        let text = self.lb.request(&json!({"v": 1, "id": id, "command": command}).to_string());
        let response: Response = serde_json::from_str(&text).unwrap_or_else(|e| panic!("the reply is not a response: {e}: {text}"));
        assert_eq!(response.v, 1);
        assert_eq!(response.id, id, "a response carries the number of its request");
        response
    }
    fn ok(&self, command: Value) -> Vec<Event> {
        match self.call(command.clone()).outcome {
            Outcome::Ok { events } => events,
            other => panic!("{command} was not accepted: {other:?}"),
        }
    }
    fn refused(&self, command: Value) -> (RejectCode, String) {
        match self.call(command.clone()).outcome {
            Outcome::Rejected { code, message } => (code, message),
            other => panic!("{command} was not refused: {other:?}"),
        }
    }
    fn start(&self, id: &str) -> Vec<Event> {
        self.ok(json!({"type": "start_session", "session_id": id, "backend": "claude", "cwd": "C:/work"}))
    }
    fn send(&self, id: &str, text: &str) -> Vec<Event> {
        self.ok(json!({"type": "send_message", "session_id": id, "from": "owner", "text": text}))
    }
    /// Waits until the stand-ins have been asked `what` exactly `n` times: a backend is stopped after the supervisor's lock
    /// is released, so a state that is already visible does not yet mean the stop has happened.
    fn wait_for_calls(&self, what: &str, n: usize) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while self.world.count(what) != n {
            assert!(Instant::now() < deadline, "{what} was asked {} times, not {n}", self.world.count(what));
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    fn sessions(&self) -> Vec<SessionSummary> {
        match self.call(json!({"type": "list_sessions"})).outcome {
            Outcome::Sessions { sessions } => sessions,
            other => panic!("not a list: {other:?}"),
        }
    }
    fn state(&self, id: &str) -> Option<SessionState> {
        self.sessions().into_iter().find(|s| s.session_id == id).map(|s| s.state)
    }
    fn wait_for(&self, id: &str, want: SessionState) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while self.state(id) != Some(want) {
            assert!(Instant::now() < deadline, "session {id} never became {want:?}; it is {:?}", self.state(id));
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    fn log(&self, id: &str) -> Vec<Event> {
        self.ok(json!({"type": "replay", "session_id": id, "after_seq": 0}))
    }
}

fn types(events: &[Event]) -> Vec<String> {
    events.iter().map(|e| serde_json::to_value(&e.kind).unwrap()["type"].as_str().unwrap().to_string()).collect()
}

fn raw(path: &Path) -> Connection {
    let c = Connection::open(path).unwrap();
    c.busy_timeout(Duration::from_secs(5)).unwrap();
    c
}

#[test]
fn a_session_starts_and_the_start_is_the_first_event_in_its_log() {
    let rig = Rig::new();
    let events = rig.start("s1");
    assert_eq!(events.len(), 1);
    assert_eq!((events[0].seq, events[0].session_id.as_str(), events[0].v), (1, "s1", 1));
    assert_eq!(events[0].kind, EventKind::SessionStarted { backend: "claude".into(), cwd: "C:/work".into(), agent_id: None, model: None });
    let sessions = rig.sessions();
    assert_eq!(sessions, vec![SessionSummary { session_id: "s1".into(), backend: "claude".into(), cwd: "C:/work".into(), state: SessionState::Idle, last_seq: 1, agent_id: None, model: None }]);
    let spec = rig.world.started.lock().unwrap().clone();
    assert_eq!(spec, vec![StartSpec { session_id: "s1".into(), backend: "claude".into(), cwd: "C:/work".into(), resume: false, had_messages: false, agent_id: None, model: None }]);
    assert_eq!(rig.log("s1"), events, "the log holds what the reply said it appended");
}

#[test]
fn a_turn_is_recorded_in_order_and_the_stream_and_the_log_say_the_same() {
    let rig = Rig::new();
    rig.start("s1");
    let sent = rig.send("s1", "hello");
    assert_eq!(sent[0].kind, EventKind::MessageSent { from: "owner".into(), text: "hello".into() });
    rig.wait_for("s1", SessionState::Idle);
    let log = rig.log("s1");
    assert_eq!(types(&log), vec!["session_started", "message_sent", "agent_text", "turn_ended"]);
    assert_eq!(log[2].kind, EventKind::AgentText { text: "echo: hello".into() });
    assert_eq!(log.iter().map(|e| e.seq).collect::<Vec<_>>(), vec![1, 2, 3, 4]);
    assert!(log.windows(2).all(|w| w[0].at_ms < w[1].at_ms), "the clock ran forward in log order");

    // what the stream carried, as text, parsed back, is the log
    let streamed: Vec<Event> = rig.lb.drain_events().iter().map(|t| serde_json::from_str(t).unwrap()).collect();
    assert_eq!(streamed, log);
    assert_eq!(rig.sessions()[0].last_seq, 4);
}

#[test]
fn the_message_is_in_the_log_before_the_backend_is_told() {
    let world = World::default();
    let rig_dir = Dir::new();
    *world.log_path.lock().unwrap() = Some(rig_dir.file());
    let world = Arc::new(world);
    let sup = Supervisor::open(&rig_dir.file(), Arc::new(Factory(world.clone())), clock()).unwrap();
    let lb = Loopback::new(&sup);
    let call = |id: u64, command: Value| lb.request(&json!({"v": 1, "id": id, "command": command}).to_string());
    call(1, json!({"type": "start_session", "session_id": "s1", "backend": "claude", "cwd": "C:/work"}));
    for (n, text) in ["one", "two", "three"].iter().enumerate() {
        call(2 + n as u64, json!({"type": "send_message", "session_id": "s1", "from": "owner", "text": text}));
        let deadline = Instant::now() + Duration::from_secs(10);
        while !matches!(last_kind_in_log(&rig_dir.file(), "s1"), Some(EventKind::TurnEnded { .. })) {
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    assert_eq!(*world.log_checks.lock().unwrap(), vec![true, true, true]);
}

#[test]
fn a_refused_command_leaves_no_trace_in_the_log() {
    let rig = Rig::new();
    rig.start("s1");
    rig.send("s1", "hello");
    rig.wait_for("s1", SessionState::Idle);
    let before = rig.log("s1");
    let calls_before = rig.world.calls.lock().unwrap().len();

    assert_eq!(rig.refused(json!({"type": "send_message", "session_id": "nobody", "from": "owner", "text": "x"})).0, RejectCode::UnknownSession);
    assert_eq!(rig.refused(json!({"type": "resume", "session_id": "s1"})).0, RejectCode::WrongState, "it is not suspended");
    assert_eq!(rig.refused(json!({"type": "interrupt", "session_id": "s1"})).0, RejectCode::WrongState, "nothing is running");
    assert_eq!(rig.refused(json!({"type": "answer_approval", "session_id": "s1", "request_id": "r", "allow": true})).0, RejectCode::WrongState);
    assert_eq!(rig.refused(json!({"type": "start_session", "session_id": "s1", "backend": "claude", "cwd": "C:/work"})).0, RejectCode::SessionExists);
    assert_eq!(rig.refused(json!({"type": "replay", "session_id": "nobody", "after_seq": 0})).0, RejectCode::UnknownSession);

    assert_eq!(rig.log("s1"), before);
    assert_eq!(rig.world.calls.lock().unwrap().len(), calls_before, "and no backend was touched");
}

#[test]
fn what_cannot_be_understood_is_answered_with_a_refusal_that_keeps_the_number_when_there_is_one() {
    let rig = Rig::new();
    let reject = |text: &str| -> (u64, RejectCode) {
        let response: Response = serde_json::from_str(&rig.lb.request(text)).unwrap();
        assert_eq!(response.v, 1);
        match response.outcome {
            Outcome::Rejected { code, .. } => (response.id, code),
            other => panic!("{text}: {other:?}"),
        }
    };
    assert_eq!(reject("not json at all"), (0, RejectCode::MalformedRequest));
    assert_eq!(reject(""), (0, RejectCode::MalformedRequest));
    assert_eq!(reject(r#"{"v":1,"id":5,"command":{"type":"end","session_id":"s","force":true}}"#), (5, RejectCode::MalformedRequest));
    assert_eq!(reject(r#"{"v":1,"id":6,"command":{"type":"teleport"}}"#), (6, RejectCode::MalformedRequest));
    assert_eq!(reject(r#"{"id":9}"#), (9, RejectCode::MalformedRequest));
    // another version is refused as that, even when its command is one this version cannot read
    assert_eq!(reject(r#"{"v":2,"id":7,"command":{"type":"future_thing","x":1}}"#), (7, RejectCode::UnsupportedVersion));
    assert_eq!(reject(r#"{"v":0,"id":8,"command":{"type":"list_sessions"}}"#), (8, RejectCode::UnsupportedVersion));
    assert!(rig.sessions().is_empty());
}

#[test]
fn names_and_sizes_that_are_not_acceptable_are_refused_before_anything_starts() {
    let rig = Rig::new();
    let start = |id: &str, backend: &str, cwd: &str| rig.refused(json!({"type": "start_session", "session_id": id, "backend": backend, "cwd": cwd})).0;
    for bad in ["", "a b", "a/b", "a\\b", "a:b", "..", &"x".repeat(129)] {
        assert_eq!(start(bad, "claude", "C:/work"), RejectCode::MalformedRequest, "session id {bad:?}");
    }
    assert_eq!(start("s1", "", "C:/work"), RejectCode::MalformedRequest);
    assert_eq!(start("s1", "claude", ""), RejectCode::MalformedRequest);
    assert!(rig.sessions().is_empty());
    assert!(rig.world.started.lock().unwrap().is_empty());

    rig.start("s-1_A.b");
    assert_eq!(rig.refused(json!({"type": "send_message", "session_id": "s-1_A.b", "from": "owner", "text": ""})).0, RejectCode::MalformedRequest);
    assert_eq!(rig.refused(json!({"type": "send_message", "session_id": "s-1_A.b", "from": "", "text": "x"})).0, RejectCode::MalformedRequest);
    assert_eq!(rig.refused(json!({"type": "send_message", "session_id": "s-1_A.b", "from": "owner", "text": "x".repeat(4 * 1024 * 1024 + 1)})).0, RejectCode::MalformedRequest);
    assert_eq!(rig.log("s-1_A.b").len(), 1);
    // the largest message whose echo ("echo: " and the text) is still within what a backend may send back
    rig.send("s-1_A.b", &"x".repeat(4 * 1024 * 1024 - "echo: ".len()));
    rig.wait_for("s-1_A.b", SessionState::Idle);
}

#[test]
fn a_tool_that_needs_approval_stops_the_session_until_it_is_answered() {
    let rig = Rig::new();
    rig.start("s1");
    rig.send("s1", "ask:Bash");
    rig.wait_for("s1", SessionState::WaitingApproval);
    assert_eq!(types(&rig.log("s1")), vec!["session_started", "message_sent", "agent_text", "approval_requested"]);

    assert_eq!(rig.refused(json!({"type": "send_message", "session_id": "s1", "from": "owner", "text": "meanwhile"})).0, RejectCode::WrongState);
    assert_eq!(rig.refused(json!({"type": "answer_approval", "session_id": "s1", "request_id": "some-other", "allow": true})).0, RejectCode::WrongState);
    assert_eq!(rig.world.count("answer"), 0, "an answer to a request that was never made reached nobody");

    let answered = rig.ok(json!({"type": "answer_approval", "session_id": "s1", "request_id": "req-1", "allow": false}));
    assert_eq!(answered[0].kind, EventKind::ApprovalAnswered { request_id: "req-1".into(), allow: false });
    assert_eq!(rig.world.calls_of("answer"), vec!["s1/answer:req-1:false".to_string()]);
    rig.wait_for("s1", SessionState::Idle);
    assert_eq!(types(&rig.log("s1")), vec!["session_started", "message_sent", "agent_text", "approval_requested", "approval_answered", "agent_text", "turn_ended"]);
    // the same request cannot be answered twice
    assert_eq!(rig.refused(json!({"type": "answer_approval", "session_id": "s1", "request_id": "req-1", "allow": true})).0, RejectCode::WrongState);
}

#[test]
fn an_interrupt_reaches_the_backend_and_is_recorded_while_a_turn_runs_and_not_otherwise() {
    let rig = Rig::new();
    rig.start("s1");
    assert_eq!(rig.refused(json!({"type": "interrupt", "session_id": "s1"})).0, RejectCode::WrongState);
    rig.send("s1", "quiet");
    assert_eq!(rig.state("s1"), Some(SessionState::Running));
    let interrupted = rig.ok(json!({"type": "interrupt", "session_id": "s1"}));
    assert_eq!(interrupted[0].kind, EventKind::Interrupted {});
    assert_eq!(rig.world.calls_of("interrupt"), vec!["s1/interrupt".to_string()]);
    assert_eq!(rig.state("s1"), Some(SessionState::Running), "the turn ends when the backend says so, not when it is asked to");
    // the backend answers the interrupt by ending the turn
    let sink = rig.world.sinks.lock().unwrap()["s1"].clone();
    sink(BackendEvent::TurnEnded { ok: false, reason: Some("interrupted".into()) });
    assert_eq!(rig.state("s1"), Some(SessionState::Idle));
    assert_eq!(types(&rig.log("s1")), vec!["session_started", "message_sent", "interrupted", "turn_ended"]);
}

#[test]
fn a_message_to_a_session_whose_turn_is_running_is_refused_and_reaches_nobody() {
    let rig = Rig::new();
    rig.start("s1");
    rig.send("s1", "quiet");
    assert_eq!(rig.state("s1"), Some(SessionState::Running));
    let (code, message) = rig.refused(json!({"type": "send_message", "session_id": "s1", "from": "owner", "text": "meanwhile"}));
    assert_eq!(code, RejectCode::WrongState);
    assert!(message.contains("turn") || message.contains("running"), "{message}");
    assert_eq!(rig.world.count("send"), 1, "the second message reached no backend");
    assert_eq!(types(&rig.log("s1")), vec!["session_started", "message_sent"], "and left nothing in the log");
    // once the backend says the turn is over, the next message is accepted
    let sink = rig.world.sinks.lock().unwrap()["s1"].clone();
    sink(BackendEvent::TurnEnded { ok: true, reason: None });
    assert_eq!(rig.state("s1"), Some(SessionState::Idle));
    rig.send("s1", "now");
    assert_eq!(rig.world.count("send"), 2);
}

#[test]
fn an_interrupt_while_an_approval_waits_ends_the_turn_and_does_not_fail_the_session() {
    // the real CLI withdraws the request and prints an aborted result (ADR 0018): the turn ends while the session waits on an approval
    let rig = Rig::new();
    rig.start("s1");
    rig.send("s1", "ask:Bash");
    rig.wait_for("s1", SessionState::WaitingApproval);
    let interrupted = rig.ok(json!({"type": "interrupt", "session_id": "s1"}));
    assert_eq!(interrupted[0].kind, EventKind::Interrupted {});
    assert_eq!(rig.state("s1"), Some(SessionState::WaitingApproval));
    let sink = rig.world.sinks.lock().unwrap()["s1"].clone();
    sink(BackendEvent::TurnEnded { ok: false, reason: Some("error_during_execution (aborted_tools)".into()) });
    assert_eq!(rig.state("s1"), Some(SessionState::Idle), "not suspended by a backend that broke the rules");
    assert_eq!(types(&rig.log("s1")), vec!["session_started", "message_sent", "agent_text", "approval_requested", "interrupted", "turn_ended"]);
    // the request that waited is moot, and the session takes the next message
    assert_eq!(rig.refused(json!({"type": "answer_approval", "session_id": "s1", "request_id": "req-1", "allow": true})).0, RejectCode::WrongState);
    rig.send("s1", "quiet");
    assert_eq!(rig.world.count("send"), 2);
}

#[test]
fn words_after_a_request_for_an_approval_mean_it_was_withdrawn_and_nothing_waits_any_more() {
    let rig = Rig::new();
    rig.start("s1");
    rig.send("s1", "ask:Bash");
    rig.wait_for("s1", SessionState::WaitingApproval);
    let sink = rig.world.sinks.lock().unwrap()["s1"].clone();
    sink(BackendEvent::Text("carried on".into()));
    assert_eq!(rig.state("s1"), Some(SessionState::Running), "not suspended by a backend that broke the rules");
    // the request is moot: nobody can answer it
    assert_eq!(rig.refused(json!({"type": "answer_approval", "session_id": "s1", "request_id": "req-1", "allow": true})).0, RejectCode::WrongState);
    assert_eq!(rig.world.count("answer"), 0);
    sink(BackendEvent::TurnEnded { ok: true, reason: None });
    assert_eq!(rig.state("s1"), Some(SessionState::Idle));
    assert_eq!(types(&rig.log("s1")), vec!["session_started", "message_sent", "agent_text", "approval_requested", "agent_text", "turn_ended"]);
}

#[test]
fn a_backend_is_told_whether_the_session_has_had_a_message_when_it_is_resumed() {
    let rig = Rig::new();
    rig.start("quiet");
    rig.ok(json!({"type": "suspend", "session_id": "quiet"}));
    rig.ok(json!({"type": "resume", "session_id": "quiet"}));
    rig.start("talked");
    rig.send("talked", "quiet");
    let sink = rig.world.sinks.lock().unwrap()["talked"].clone();
    sink(BackendEvent::TurnEnded { ok: true, reason: None });
    rig.ok(json!({"type": "suspend", "session_id": "talked"}));
    rig.ok(json!({"type": "resume", "session_id": "talked"}));
    let specs = rig.world.started.lock().unwrap().clone();
    let of = |id: &str| specs.iter().filter(|s| s.session_id == id).map(|s| (s.resume, s.had_messages)).collect::<Vec<_>>();
    assert_eq!(of("quiet"), vec![(false, false), (true, false)]);
    assert_eq!(of("talked"), vec![(false, false), (true, true)]);
    // and it is the same after the app is closed and opened again: the count comes from the log
    let mut rig = rig;
    rig.reopen();
    rig.ok(json!({"type": "resume", "session_id": "talked"}));
    let specs = rig.world.started.lock().unwrap().clone();
    assert_eq!(specs.iter().filter(|s| s.session_id == "talked").last().map(|s| (s.resume, s.had_messages)), Some((true, true)));
}

#[test]
fn a_resumed_session_starts_on_the_agent_and_model_it_was_started_with() {
    let mut rig = Rig::new();
    let events = rig.ok(json!({"type": "start_session", "session_id": "s1", "backend": "claude", "cwd": "C:/work", "agent_id": "a1", "model": "claude-sonnet-5-5"}));
    assert_eq!(events[0].kind, EventKind::SessionStarted { backend: "claude".into(), cwd: "C:/work".into(), agent_id: Some("a1".into()), model: Some("claude-sonnet-5-5".into()) });
    rig.ok(json!({"type": "start_session", "session_id": "plain", "backend": "claude", "cwd": "C:/work"}));
    let first = rig.world.started.lock().unwrap().clone();
    assert_eq!((first[0].agent_id.as_deref(), first[0].model.as_deref()), (Some("a1"), Some("claude-sonnet-5-5")), "the backend is started on the agent and the model");
    assert_eq!((first[1].agent_id.clone(), first[1].model.clone()), (None, None), "a session that is no agent names neither");
    let summary = rig.sessions().into_iter().find(|s| s.session_id == "s1").unwrap();
    assert_eq!((summary.agent_id.as_deref(), summary.model.as_deref()), (Some("a1"), Some("claude-sonnet-5-5")));

    // suspended and resumed in the same run: the same agent and model, on a resume
    rig.ok(json!({"type": "suspend", "session_id": "s1"}));
    rig.ok(json!({"type": "resume", "session_id": "s1"}));
    // and after the app was closed and opened again: the log is what remembers them
    rig.reopen();
    let after = rig.sessions().into_iter().find(|s| s.session_id == "s1").unwrap();
    assert_eq!((after.agent_id.as_deref(), after.model.as_deref()), (Some("a1"), Some("claude-sonnet-5-5")), "the log was read back with them");
    rig.ok(json!({"type": "resume", "session_id": "s1"}));
    rig.ok(json!({"type": "resume", "session_id": "plain"}));

    let all = rig.world.started.lock().unwrap().clone();
    let s1: Vec<_> = all.iter().filter(|s| s.session_id == "s1").collect();
    assert_eq!(s1.len(), 3, "started, resumed, resumed after a reopen");
    for spec in &s1 {
        assert_eq!((spec.agent_id.as_deref(), spec.model.as_deref()), (Some("a1"), Some("claude-sonnet-5-5")), "{spec:?}");
    }
    assert_eq!(s1.iter().map(|s| s.resume).collect::<Vec<_>>(), vec![false, true, true]);
    let plain = all.iter().filter(|s| s.session_id == "plain").last().unwrap();
    assert!(plain.resume && plain.agent_id.is_none() && plain.model.is_none(), "{plain:?}");
}

#[test]
fn a_start_with_a_model_that_is_not_a_name_or_an_agent_that_is_not_a_field_is_refused_and_nothing_is_logged() {
    let rig = Rig::new();
    for (agent, model) in [(json!(null), json!("--dangerous")), (json!(null), json!("")), (json!(null), json!("two words")), (json!(null), json!("x".repeat(129))), (json!(""), json!(null)), (json!("bad\nid"), json!(null))] {
        let (code, _) = rig.refused(json!({"type": "start_session", "session_id": "s1", "backend": "claude", "cwd": "C:/work", "agent_id": agent, "model": model}));
        assert_eq!(code, RejectCode::MalformedRequest, "agent {agent} model {model}");
    }
    assert_eq!(rig.sessions(), vec![], "no refused start made a session");
    assert!(rig.world.started.lock().unwrap().is_empty(), "no backend was started for a refused start");
    // the same id is still free
    rig.start("s1");
}

/// A factory that writes down which backend each start was for and says it was its own.
struct Named {
    name: &'static str,
    starts: Arc<Mutex<Vec<(String, StartSpec)>>>,
    limit: Option<GateLimit>,
}

impl BackendFactory for Named {
    fn start(&self, spec: &StartSpec, sink: BackendSink) -> Result<Arc<dyn SessionBackend>, String> {
        self.starts.lock().unwrap().push((self.name.to_string(), spec.clone()));
        let world = Arc::new(World::default());
        Ok(Arc::new(Fake { world, session: spec.session_id.clone(), sink, stuck: Gate::default() }))
    }
    fn gate_limits(&self) -> Vec<GateLimit> {
        self.limit.clone().into_iter().collect()
    }
}

#[test]
fn a_router_starts_each_session_on_the_factory_its_backend_names_and_refuses_an_unregistered_one() {
    let starts = Arc::new(Mutex::new(Vec::new()));
    let shared = GateLimit { what: "a tool the settings allow", why: "decided before the host is asked" };
    let router = RouterFactory::new()
        .with("claude", Arc::new(Named { name: "the claude factory", starts: starts.clone(), limit: Some(shared.clone()) }))
        .with("codex", Arc::new(Named { name: "the codex factory", starts: starts.clone(), limit: Some(shared.clone()) }));
    assert_eq!(router.backends(), vec!["claude".to_string(), "codex".to_string()]);
    assert_eq!(router.gate_limits(), vec![shared.clone()], "a limit two factories share is said once");

    let dir = Dir::new();
    let sup = Supervisor::open(&dir.file(), Arc::new(router), clock()).unwrap();
    let lb = Loopback::new(&sup);
    let ask = |n: u64, command: Value| -> Outcome {
        let text = lb.request(&json!({"v": 1, "id": n, "command": command}).to_string());
        serde_json::from_str::<Response>(&text).unwrap().outcome
    };
    let start = |n: u64, id: &str, backend: &str, model: Option<&str>| {
        let mut command = json!({"type": "start_session", "session_id": id, "backend": backend, "cwd": "C:/work", "agent_id": format!("agent-{id}")});
        if let Some(model) = model {
            command["model"] = json!(model);
        }
        ask(n, command)
    };
    assert!(matches!(start(1, "c1", "claude", Some("Claude-Opus-5-5[1m]/x:y")), Outcome::Ok { .. }));
    assert!(matches!(start(2, "x1", "codex", Some("gpt-5")), Outcome::Ok { .. }));
    assert!(matches!(start(3, "c2", "claude", None), Outcome::Ok { .. }));

    let seen = starts.lock().unwrap().clone();
    let by = |who: &str, session: &str| seen.iter().find(|(n, s)| n == who && s.session_id == session).map(|(_, s)| s.clone());
    let c1 = by("the claude factory", "c1").expect("the Claude factory started c1");
    assert_eq!((c1.model.as_deref(), c1.agent_id.as_deref()), (Some("Claude-Opus-5-5[1m]/x:y"), Some("agent-c1")), "the factory is given the session's model and agent");
    let x1 = by("the codex factory", "x1").expect("the Codex factory started x1");
    assert_eq!((x1.backend.as_str(), x1.model.as_deref()), ("codex", Some("gpt-5")));
    assert_eq!(by("the claude factory", "c2").unwrap().model, None, "a session that names no model is given none");
    assert!(by("the codex factory", "c1").is_none() && by("the claude factory", "x1").is_none(), "no session went to the other factory");

    // a backend nobody registered is refused with the names that are, and the session says so in its log
    match start(4, "g1", "gemini", None) {
        Outcome::Rejected { code, message } => {
            assert_eq!(code, RejectCode::BackendUnavailable);
            assert!(message.contains("gemini") && message.contains("claude, codex"), "{message}");
        }
        other => panic!("an unregistered backend was not refused: {other:?}"),
    }
    assert_eq!(seen.len(), 3, "no factory was asked to start the refused one");
    // a name registered twice is the later factory, and with nothing registered the refusal says so
    let later = RouterFactory::new()
        .with("claude", Arc::new(Named { name: "first", starts: starts.clone(), limit: None }))
        .with("claude", Arc::new(Named { name: "second", starts: starts.clone(), limit: None }));
    let probe = StartSpec { session_id: "later".into(), backend: "claude".into(), cwd: "C:/work".into(), resume: false, had_messages: false, agent_id: None, model: None };
    later.start(&probe, Arc::new(|_| {})).ok().expect("the later factory starts it");
    assert_eq!(starts.lock().unwrap().last().map(|(n, _)| n.clone()), Some("second".to_string()), "the factory registered last for a name is the one used");
    // a resume is passed on as it is: the agent and the model of the session reach the factory the backend names
    let resumes = RouterFactory::new().with("claude", Arc::new(Named { name: "resumer", starts: starts.clone(), limit: None }));
    let again = StartSpec { session_id: "again".into(), backend: "claude".into(), cwd: "C:/work".into(), resume: true, had_messages: true, agent_id: Some("agent-again".into()), model: Some("Claude-Opus-5-5[1m]/x:y".into()) };
    resumes.start(&again, Arc::new(|_| {})).ok().expect("a resume is started");
    assert_eq!(starts.lock().unwrap().last().map(|(_, s)| s.clone()), Some(again), "the router changes nothing in a resume's spec");
    // two factories that each have a limit of their own: the router says both
    let other = GateLimit { what: "a command the sandbox runs", why: "the server judges it safe" };
    let two = RouterFactory::new()
        .with("claude", Arc::new(Named { name: "a", starts: starts.clone(), limit: Some(shared.clone()) }))
        .with("codex", Arc::new(Named { name: "b", starts: starts.clone(), limit: Some(other.clone()) }));
    let said = two.gate_limits();
    assert!(said.len() == 2 && said.contains(&shared) && said.contains(&other), "the limits of every factory: {said:?}");
    let empty = RouterFactory::new();
    let limits = empty.gate_limits();
    assert_eq!(limits.len(), 1, "an empty router does not claim the gate holds everything: {limits:?}");
    assert!(limits[0].what == "anything" && limits[0].why.contains("no backend is registered"), "{limits:?}");
    let err = empty.start(&StartSpec { session_id: "e".into(), backend: "claude".into(), cwd: "C:/work".into(), resume: false, had_messages: false, agent_id: None, model: None }, Arc::new(|_| {})).err().unwrap();
    assert!(err.contains("none"), "{err}");
    sup.shutdown();
}

#[test]
fn a_model_in_a_log_that_is_not_a_name_never_reaches_a_backend() {
    let world = Arc::new(World::default());
    let dir = Dir::new();
    {
        // as if the log had been written by something else: a start that names an option as its model
        let mut log = EventLog::open(&dir.file()).unwrap();
        log.append("odd", 1, &EventKind::SessionStarted { backend: "claude".into(), cwd: "C:/work".into(), agent_id: Some("a1".into()), model: Some("--dangerously-do-it".into()) }).unwrap();
        log.append("fine", 1, &EventKind::SessionStarted { backend: "claude".into(), cwd: "C:/work".into(), agent_id: None, model: Some("a.b_c:d[1m]/x".into()) }).unwrap();
        // the longest name a model may be, and one byte more
        log.append("longest", 1, &EventKind::SessionStarted { backend: "claude".into(), cwd: "C:/work".into(), agent_id: None, model: Some("m".repeat(128)) }).unwrap();
        log.append("toolong", 1, &EventKind::SessionStarted { backend: "claude".into(), cwd: "C:/work".into(), agent_id: None, model: Some("m".repeat(129)) }).unwrap();
    }
    let sup = Supervisor::open(&dir.file(), Arc::new(Factory(world.clone())), clock()).unwrap();
    let lb = Loopback::new(&sup);
    let ask = |n: u64, command: Value| serde_json::from_str::<Response>(&lb.request(&json!({"v": 1, "id": n, "command": command}).to_string())).unwrap().outcome;
    match ask(1, json!({"type": "resume", "session_id": "odd"})) {
        Outcome::Rejected { code, message } => {
            assert_eq!(code, RejectCode::BackendUnavailable);
            assert!(message.contains("not a name"), "{message}");
        }
        other => panic!("a resume on an option as a model was not refused: {other:?}"),
    }
    assert!(world.started.lock().unwrap().is_empty(), "no backend was started for it");
    // the one with a real model is resumed on it
    assert!(matches!(ask(2, json!({"type": "resume", "session_id": "fine"})), Outcome::Ok { .. }));
    assert_eq!(world.started.lock().unwrap().iter().map(|s| (s.session_id.clone(), s.model.clone())).collect::<Vec<_>>(), vec![("fine".to_string(), Some("a.b_c:d[1m]/x".to_string()))], "every character a model may have is let through at launch, as it is at the start");
    // the length too: 128 bytes is a name at launch as it is at the start, 129 is not
    assert!(matches!(ask(3, json!({"type": "resume", "session_id": "longest"})), Outcome::Ok { .. }), "a model of 128 bytes is resumed");
    assert!(matches!(ask(4, json!({"type": "resume", "session_id": "toolong"})), Outcome::Rejected { code: RejectCode::BackendUnavailable, .. }), "a model of 129 bytes is not");
    let seen: Vec<(String, usize)> = world.started.lock().unwrap().iter().map(|s| (s.session_id.clone(), s.model.as_deref().map_or(0, str::len))).collect();
    assert_eq!(seen, vec![("fine".to_string(), 13), ("longest".to_string(), 128)], "nothing was started for the 129-byte one");
    sup.shutdown();
}

/// What is and is not a model's name, the one table both ways in are held to: a start command, and a log the supervisor reads when a session is resumed.
fn models() -> (Vec<String>, Vec<String>) {
    let mut good: Vec<String> = ["claude-sonnet-5-5", "a.b_c:d[1m]/x", "A1", "x", "a-b", &"m".repeat(101), &"m".repeat(127), &"m".repeat(128)].map(str::to_string).to_vec();
    // each punctuation mark a name may have, as its first byte; and 128 bytes of every kind of character at once
    good.extend([".x", "_x", ":x", "[x", "]x", "/x"].map(str::to_string));
    good.push(format!("{}abcdefgh", "a.b_c:d[1m]/".repeat(10)));
    assert_eq!(good.last().unwrap().len(), 128);
    let mut bad: Vec<String> = ["", "two words", "--dangerous", "-x", "a;b", "a\\b", "a$b", "caf\u{e9}", &"m".repeat(129), &format!("-{}", "m".repeat(127))].map(str::to_string).to_vec();
    // every byte value that is not a letter, a digit or one of . - _ : [ ] / , in the middle of a name (as a character: 128 and up are not ASCII)
    for b in 0u32..=255 {
        let c = char::from_u32(b).unwrap();
        if !(c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ':' | '[' | ']' | '/')) {
            bad.push(format!("a{c}b"));
        }
    }
    (good, bad)
}

#[test]
fn a_model_is_a_name_the_same_way_in_a_start_as_in_a_log_that_is_resumed() {
    let (good, bad) = models();
    // a start command, with and without an agent: a model of a stored agent is checked the way any other is
    let rig = Rig::new();
    for (i, model) in good.iter().chain(bad.iter()).enumerate() {
        let mut command = json!({"type": "start_session", "session_id": format!("s{i}"), "backend": if i % 3 == 0 { "codex" } else { "claude" }, "cwd": "C:/work", "model": model});
        if i % 2 == 1 {
            command["agent_id"] = json!("agent-1");
        }
        if i < good.len() {
            let events = rig.ok(command);
            assert!(matches!(&events[0].kind, EventKind::SessionStarted { model: Some(m), .. } if m == model), "{model:?} is a name at a start");
        } else {
            assert_eq!(rig.refused(command).0, RejectCode::MalformedRequest, "{model:?} is not a name at a start");
        }
    }
    let started: Vec<Option<String>> = rig.world.started.lock().unwrap().iter().map(|s| s.model.clone()).collect();
    assert_eq!(started, good.iter().cloned().map(Some).collect::<Vec<_>>(), "a backend was started for each name and for nothing else");

    // a log (written by something else, as far as the supervisor knows) that names each of them
    let world = Arc::new(World::default());
    let dir = Dir::new();
    {
        let mut log = EventLog::open(&dir.file()).unwrap();
        for (i, model) in good.iter().chain(bad.iter()).enumerate() {
            log.append(&format!("l{i}"), 1, &EventKind::SessionStarted { backend: if i % 3 == 0 { "codex" } else { "claude" }.into(), cwd: "C:/work".into(), agent_id: None, model: Some(model.clone()) }).unwrap();
        }
    }
    let sup = Supervisor::open(&dir.file(), Arc::new(Factory(world.clone())), clock()).unwrap();
    let lb = Loopback::new(&sup);
    for (i, model) in good.iter().chain(bad.iter()).enumerate() {
        let text = lb.request(&json!({"v": 1, "id": i as u64 + 1, "command": {"type": "resume", "session_id": format!("l{i}")}}).to_string());
        let outcome = serde_json::from_str::<Response>(&text).unwrap().outcome;
        if i < good.len() {
            assert!(matches!(outcome, Outcome::Ok { .. }), "{model:?} is a name in a log: {outcome:?}");
        } else {
            assert!(matches!(outcome, Outcome::Rejected { code: RejectCode::BackendUnavailable, .. }), "{model:?} is not a name in a log: {outcome:?}");
        }
    }
    let resumed: Vec<Option<String>> = world.started.lock().unwrap().iter().map(|s| s.model.clone()).collect();
    assert_eq!(resumed, good.iter().cloned().map(Some).collect::<Vec<_>>(), "a backend was resumed for each name and for nothing else");
    sup.shutdown();
}

#[test]
fn an_idle_session_can_be_suspended_and_resumed_by_its_id_and_a_running_one_cannot_be_suspended() {
    let rig = Rig::new();
    rig.start("s1");
    rig.send("s1", "quiet");
    assert_eq!(rig.refused(json!({"type": "suspend", "session_id": "s1"})).0, RejectCode::WrongState, "a turn is running");
    rig.world.sinks.lock().unwrap()["s1"].clone()(BackendEvent::TurnEnded { ok: true, reason: None });
    assert_eq!(rig.world.count("stop"), 0);

    let suspended = rig.ok(json!({"type": "suspend", "session_id": "s1"}));
    assert!(matches!(&suspended[0].kind, EventKind::Suspended { .. }));
    assert_eq!(rig.state("s1"), Some(SessionState::Suspended));
    assert_eq!(rig.world.count("stop"), 1, "the process was ended");
    assert_eq!(rig.refused(json!({"type": "send_message", "session_id": "s1", "from": "owner", "text": "x"})).0, RejectCode::WrongState);

    let resumed = rig.ok(json!({"type": "resume", "session_id": "s1"}));
    assert_eq!(resumed[0].kind, EventKind::Resumed {});
    assert_eq!(rig.state("s1"), Some(SessionState::Idle));
    let specs = rig.world.started.lock().unwrap().clone();
    assert_eq!(specs.len(), 2);
    assert_eq!((specs[1].session_id.as_str(), specs[1].resume), ("s1", true), "the new process is told it continues a session");
    rig.send("s1", "again");
    rig.wait_for("s1", SessionState::Idle);
    assert_eq!(types(&rig.log("s1")), vec!["session_started", "message_sent", "turn_ended", "suspended", "resumed", "message_sent", "agent_text", "turn_ended"]);
}

#[test]
fn ending_a_session_ends_its_process_and_nothing_more_is_accepted() {
    let rig = Rig::new();
    rig.start("s1");
    rig.send("s1", "quiet");
    let ended = rig.ok(json!({"type": "end", "session_id": "s1"}));
    assert!(matches!(&ended[0].kind, EventKind::SessionEnded { .. }));
    assert_eq!(rig.world.count("stop"), 1);
    assert_eq!(rig.state("s1"), Some(SessionState::Ended));
    for command in [
        json!({"type": "send_message", "session_id": "s1", "from": "owner", "text": "x"}),
        json!({"type": "end", "session_id": "s1"}),
        json!({"type": "resume", "session_id": "s1"}),
        json!({"type": "suspend", "session_id": "s1"}),
        json!({"type": "interrupt", "session_id": "s1"}),
    ] {
        assert_eq!(rig.refused(command).0, RejectCode::WrongState);
    }
    // a late word from the ended session's backend is dropped, not written after the end
    let sink = rig.world.sinks.lock().unwrap()["s1"].clone();
    sink(BackendEvent::Text("late".into()));
    sink(BackendEvent::Failed("late".into()));
    assert_eq!(types(&rig.log("s1")).last().unwrap(), "session_ended");
}

#[test]
fn a_session_comes_back_after_the_app_is_closed_and_opened_again_and_goes_on_numbering() {
    let mut rig = Rig::new();
    rig.start("idle");
    rig.send("idle", "hello");
    rig.wait_for("idle", SessionState::Idle);
    rig.start("busy");
    rig.send("busy", "quiet");
    rig.start("done");
    rig.ok(json!({"type": "end", "session_id": "done"}));
    rig.start("parked");
    rig.ok(json!({"type": "suspend", "session_id": "parked"}));
    let before: Vec<(String, usize)> = ["idle", "busy", "done", "parked"].iter().map(|s| (s.to_string(), rig.log(s).len())).collect();
    let started_before = rig.world.started.lock().unwrap().len();

    rig.reopen();

    let states: Vec<(String, SessionState)> = rig.sessions().into_iter().map(|s| (s.session_id, s.state)).collect();
    assert_eq!(
        states,
        vec![
            ("idle".to_string(), SessionState::Suspended),
            ("busy".to_string(), SessionState::Suspended),
            ("done".to_string(), SessionState::Ended),
            ("parked".to_string(), SessionState::Suspended),
        ],
        "no process survived the app, so what was open is suspended and what was over stays over"
    );
    assert_eq!(rig.world.started.lock().unwrap().len(), started_before, "nothing is started behind the owner's back");
    let after = |s: &str| rig.log(s);
    assert_eq!(after("idle").len(), before[0].1 + 1);
    assert_eq!(after("busy").len(), before[1].1 + 1);
    assert_eq!(after("done").len(), before[2].1, "an ended session is left alone");
    assert_eq!(after("parked").len(), before[3].1, "and one already suspended is not suspended twice");
    match &after("busy").last().unwrap().kind {
        EventKind::Suspended { reason } => assert!(reason.contains("restarted"), "{reason}"),
        other => panic!("{other:?}"),
    }

    // and the conversation goes on from where the log left it
    rig.ok(json!({"type": "resume", "session_id": "busy"}));
    let specs = rig.world.started.lock().unwrap().clone();
    assert_eq!((specs.last().unwrap().session_id.as_str(), specs.last().unwrap().resume), ("busy", true));
    rig.send("busy", "back again");
    rig.wait_for("busy", SessionState::Idle);
    let log = rig.log("busy");
    assert_eq!(log.iter().map(|e| e.seq).collect::<Vec<_>>(), (1..=log.len() as u64).collect::<Vec<_>>());
    assert_eq!(types(&log)[log.len() - 5..], ["suspended", "resumed", "message_sent", "agent_text", "turn_ended"]);
}

#[test]
fn a_backend_that_dies_leaves_a_suspended_session_with_the_reason_in_the_log() {
    let rig = Rig::new();
    rig.start("s1");
    rig.send("s1", "crash");
    rig.wait_for("s1", SessionState::Suspended);
    let log = rig.log("s1");
    assert_eq!(types(&log), vec!["session_started", "message_sent", "backend_failed"]);
    assert_eq!(log[2].kind, EventKind::BackendFailed { reason: "exited with code 1".into() });
    rig.wait_for_calls("stop", 1); // what is left of the process is ended
    rig.ok(json!({"type": "resume", "session_id": "s1"}));
    assert_eq!(rig.state("s1"), Some(SessionState::Idle));
}

#[test]
fn a_message_the_backend_cannot_take_is_kept_in_the_log_and_the_failure_after_it() {
    let rig = Rig::new();
    rig.start("s1");
    let (code, message) = rig.refused(json!({"type": "send_message", "session_id": "s1", "from": "owner", "text": "fail"}));
    assert_eq!(code, RejectCode::BackendUnavailable);
    assert!(message.contains("the pipe broke"), "{message}");
    assert_eq!(types(&rig.log("s1")), vec!["session_started", "message_sent", "backend_failed"], "the owner's message is not lost, and nor is the fact it was not delivered");
    assert_eq!(rig.state("s1"), Some(SessionState::Suspended));
}

#[test]
fn a_backend_that_will_not_start_leaves_a_session_that_says_so_and_a_name_cannot_be_used_twice() {
    let rig = Rig::new();
    let (code, message) = rig.refused(json!({"type": "start_session", "session_id": "s1", "backend": "missing", "cwd": "C:/work"}));
    assert_eq!(code, RejectCode::BackendUnavailable);
    assert!(message.contains("no backend called missing"), "{message}");
    assert_eq!(types(&rig.log("s1")), vec!["session_started", "backend_failed"]);
    assert_eq!(rig.state("s1"), Some(SessionState::Suspended));
    assert_eq!(rig.refused(json!({"type": "start_session", "session_id": "s1", "backend": "claude", "cwd": "C:/work"})).0, RejectCode::SessionExists);
    // a resume that cannot start the backend suspends it again and says why
    rig.world.fail_start.store(true, Ordering::SeqCst);
    assert_eq!(rig.refused(json!({"type": "resume", "session_id": "s1"})).0, RejectCode::BackendUnavailable);
    assert_eq!(types(&rig.log("s1")), vec!["session_started", "backend_failed", "resumed", "backend_failed"]);
    assert_eq!(rig.state("s1"), Some(SessionState::Suspended));
}

#[test]
fn a_backend_that_speaks_out_of_turn_is_stopped_and_one_that_has_been_replaced_is_not_listened_to() {
    let rig = Rig::new();
    rig.start("s1");
    let first = rig.world.sinks.lock().unwrap()["s1"].clone();
    // text from an agent that was never asked anything
    first(BackendEvent::Text("surprise".into()));
    assert_eq!(rig.state("s1"), Some(SessionState::Suspended));
    let log = rig.log("s1");
    assert_eq!(types(&log), vec!["session_started", "backend_failed"]);
    match &log[1].kind {
        EventKind::BackendFailed { reason } => assert!(reason.contains("unexpected"), "{reason}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(rig.world.count("stop"), 1);

    rig.ok(json!({"type": "resume", "session_id": "s1"}));
    let seen = rig.log("s1").len();
    // the old process, still talking, is not the session's backend any more
    first(BackendEvent::TurnEnded { ok: true, reason: None });
    first(BackendEvent::Failed("late".into()));
    first(BackendEvent::Text("late".into()));
    assert_eq!(rig.log("s1").len(), seen);
    assert_eq!(rig.state("s1"), Some(SessionState::Idle));
}

#[test]
fn when_the_log_cannot_be_written_nothing_reaches_the_backend() {
    let rig = Rig::new();
    rig.start("s1");
    raw(&rig.dir.file()).execute_batch("DROP TABLE events").unwrap();
    let (code, _) = rig.refused(json!({"type": "send_message", "session_id": "s1", "from": "owner", "text": "must not be sent"}));
    assert_eq!(code, RejectCode::LogUnavailable);
    assert_eq!(rig.world.count("send"), 0, "a message is recorded before it is delivered, so one that cannot be recorded is not delivered");
}

#[test]
fn a_backend_that_answers_from_inside_the_call_does_not_deadlock_and_the_order_is_kept() {
    let world = World::default();
    world.sync.store(true, Ordering::SeqCst);
    let rig = Rig::with(world);
    rig.start("s1");
    let done = Arc::new(AtomicBool::new(false));
    let flag = done.clone();
    let rig = Arc::new(rig);
    let r = rig.clone();
    let worker = std::thread::spawn(move || {
        r.send("s1", "hello");
        flag.store(true, Ordering::SeqCst);
    });
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done.load(Ordering::SeqCst) {
        assert!(Instant::now() < deadline, "the call never returned: the supervisor waits on itself");
        std::thread::sleep(Duration::from_millis(5));
    }
    worker.join().unwrap();
    assert_eq!(types(&rig.log("s1")), vec!["session_started", "message_sent", "agent_text", "turn_ended"]);
}

#[test]
fn two_sessions_at_once_do_not_disturb_each_other_and_one_session_is_told_in_the_order_it_was_logged() {
    let world = World::default();
    world.sync.store(true, Ordering::SeqCst);
    let rig = Arc::new(Rig::with(world));
    rig.start("a");
    rig.start("b");
    rig.start("c");
    let mut workers = Vec::new();
    for name in ["a", "b"] {
        let r = rig.clone();
        workers.push(std::thread::spawn(move || {
            for n in 0..15 {
                r.send(name, &format!("{name}{n}"));
            }
        }));
    }
    // c is written to by two threads at once
    for who in 0..2 {
        let r = rig.clone();
        workers.push(std::thread::spawn(move || {
            for n in 0..15 {
                r.send("c", &format!("c{who}-{n}"));
            }
        }));
    }
    for w in workers {
        w.join().unwrap();
    }
    for (name, turns) in [("a", 15), ("b", 15), ("c", 30)] {
        let log = rig.log(name);
        assert_eq!(log.len(), 1 + 3 * turns, "{name}");
        assert_eq!(log.iter().map(|e| e.seq).collect::<Vec<_>>(), (1..=log.len() as u64).collect::<Vec<_>>(), "{name}");
        assert_eq!(rig.state(name), Some(SessionState::Idle));
    }
    let logged: Vec<String> = rig
        .log("c")
        .into_iter()
        .filter_map(|e| match e.kind {
            EventKind::MessageSent { text, .. } => Some(text),
            _ => None,
        })
        .collect();
    let told: Vec<String> = rig.world.calls.lock().unwrap().iter().filter(|(s, c)| s == "c" && c.starts_with("send:")).map(|(_, c)| c["send:".len()..].to_string()).collect();
    assert_eq!(told, logged, "the backend heard the messages in the order the log holds them");
}

#[test]
fn sessions_are_listed_in_the_order_they_began_and_a_replay_can_start_part_way() {
    let rig = Rig::new();
    for id in ["zeta", "alpha", "mid"] {
        rig.start(id);
    }
    rig.send("alpha", "x");
    rig.wait_for("alpha", SessionState::Idle);
    assert_eq!(rig.sessions().iter().map(|s| s.session_id.as_str()).collect::<Vec<_>>(), vec!["zeta", "alpha", "mid"]);
    let later = rig.ok(json!({"type": "replay", "session_id": "alpha", "after_seq": 2}));
    assert_eq!(later.iter().map(|e| e.seq).collect::<Vec<_>>(), vec![3, 4]);
    assert!(rig.ok(json!({"type": "replay", "session_id": "alpha", "after_seq": 4})).is_empty());
}

#[test]
fn a_session_whose_log_is_damaged_is_named_and_the_others_carry_on() {
    let dir = Dir::new();
    {
        let mut log = EventLog::open(&dir.file()).unwrap();
        let start = EventKind::SessionStarted { backend: "claude".into(), cwd: "C:/work".into(), agent_id: None, model: None };
        log.append("bad", 1, &start).unwrap();
        log.append("good", 2, &start).unwrap();
        // an event the rules do not allow after a start: the numbers are whole, the order is not
        log.append("bad", 3, &EventKind::TurnEnded { ok: true, reason: None }).unwrap();
        // and a session with a number missing
        log.append("holey", 4, &start).unwrap();
    }
    raw(&dir.file()).execute_batch("DROP TRIGGER events_next_number").unwrap();
    raw(&dir.file()).execute("INSERT INTO events (session_id, seq, v, at_ms, kind_json) VALUES ('holey', 3, 1, 5, '{\"type\":\"resumed\"}')", []).unwrap();
    let world = Arc::new(World::default());
    let sup = Supervisor::open(&dir.file(), Arc::new(Factory(world.clone())), clock()).unwrap();
    let lb = Loopback::new(&sup);
    let call = |id: u64, command: Value| -> Response { serde_json::from_str(&lb.request(&json!({"v": 1, "id": id, "command": command}).to_string())).unwrap() };

    let damaged = sup.damaged();
    assert_eq!(damaged.iter().map(|d| d.0.as_str()).collect::<Vec<_>>(), vec!["bad", "holey"]);
    assert!(damaged[0].1.contains("event 2"), "it says where: {}", damaged[0].1);
    assert!(damaged[1].1.contains("number is missing"), "{}", damaged[1].1);
    let Outcome::Sessions { sessions } = call(1, json!({"type": "list_sessions"})).outcome else { panic!() };
    assert_eq!(sessions.iter().map(|s| s.session_id.as_str()).collect::<Vec<_>>(), vec!["good"]);
    for name in ["bad", "holey"] {
        match call(2, json!({"type": "send_message", "session_id": name, "from": "owner", "text": "x"})).outcome {
            Outcome::Rejected { code, .. } => assert_eq!(code, RejectCode::LogUnavailable, "{name}"),
            other => panic!("{other:?}"),
        }
    }
    for name in ["bad", "BAD", "Holey", "GOOD"] {
        match call(5, json!({"type": "start_session", "session_id": name, "backend": "claude", "cwd": "C:/work"})).outcome {
            Outcome::Rejected { code, .. } => assert_eq!(code, RejectCode::SessionExists, "{name}: a damaged or existing session's name is not reused"),
            other => panic!("{name}: {other:?}"),
        }
    }
    // "good" was left open, so reopening suspended it; it resumes and works, which is the point of carrying on
    assert!(matches!(call(3, json!({"type": "resume", "session_id": "good"})).outcome, Outcome::Ok { .. }));
    match call(4, json!({"type": "send_message", "session_id": "good", "from": "owner", "text": "hello"})).outcome {
        Outcome::Ok { events } => assert_eq!(events[0].seq, 4, "start, suspended by the reopen, resumed, then the message"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_name_another_copy_of_the_app_has_already_put_in_the_log_cannot_be_started_again() {
    let rig = Rig::new();
    // a second instance of the app, working on the same file, began a session after this supervisor opened
    let mut other = EventLog::open(&rig.dir.file()).unwrap();
    other.append("elsewhere", 1, &EventKind::SessionStarted { backend: "claude".into(), cwd: "C:/other".into(), agent_id: None, model: None }).unwrap();
    assert_eq!(rig.refused(json!({"type": "start_session", "session_id": "elsewhere", "backend": "claude", "cwd": "C:/work"})).0, RejectCode::SessionExists);
    assert!(rig.world.started.lock().unwrap().is_empty(), "no process was started for it");
    assert_eq!(other.read("elsewhere", 0).unwrap().len(), 1, "and its log was not written to");
}

#[test]
fn a_session_whose_backend_event_cannot_be_recorded_is_set_aside_and_its_process_ended() {
    let rig = Rig::new();
    rig.start("s1");
    rig.start("s2");
    rig.send("s1", "quiet");
    raw(&rig.dir.file()).execute_batch("DROP TABLE events").unwrap();
    // the backend finishes its turn; the supervisor cannot write that down
    rig.world.sinks.lock().unwrap()["s1"].clone()(BackendEvent::TurnEnded { ok: true, reason: None });
    assert_eq!(rig.world.calls_of("stop"), vec!["s1/stop".to_string()], "the process whose work could not be recorded is ended, and only that one");
    assert!(rig.sessions().iter().all(|s| s.session_id != "s1"), "it is no longer listed as though it were fine");
    let damaged = rig.sup.damaged();
    assert_eq!(damaged.len(), 1);
    assert_eq!(damaged[0].0, "s1");
    assert!(damaged[0].1.contains("could not be written"), "{}", damaged[0].1);
    assert_eq!(rig.refused(json!({"type": "send_message", "session_id": "s1", "from": "owner", "text": "x"})).0, RejectCode::LogUnavailable);
}

#[test]
fn a_backend_stuck_in_send_can_still_be_interrupted_ended_and_stopped() {
    let rig = Arc::new(Rig::new());
    rig.start("s1");
    let sender = {
        let r = rig.clone();
        std::thread::spawn(move || r.call(json!({"type": "send_message", "session_id": "s1", "from": "owner", "text": "stuck"})))
    };
    let deadline = Instant::now() + Duration::from_secs(10);
    while rig.world.count("send") == 0 {
        assert!(Instant::now() < deadline, "the message never reached the backend");
        std::thread::sleep(Duration::from_millis(5));
    }
    // the send is now stuck inside the backend, holding whatever it holds
    let began = Instant::now();
    let interrupted = rig.ok(json!({"type": "interrupt", "session_id": "s1"}));
    assert!(matches!(interrupted[0].kind, EventKind::Interrupted {}));
    let ended = rig.ok(json!({"type": "end", "session_id": "s1"}));
    assert!(matches!(&ended[0].kind, EventKind::SessionEnded { .. }));
    assert!(began.elapsed() < Duration::from_secs(5), "interrupt and end waited behind the stuck send for {:?}", began.elapsed());
    assert_eq!(rig.world.calls_of("interrupt"), vec!["s1/interrupt".to_string()], "the interrupt reached the backend while its send was stuck");
    assert_eq!(rig.world.calls_of("stop"), vec!["s1/stop".to_string()], "and so did the stop");
    // the stop is what let the stuck send return, and its sender is told the backend could not take the message
    let reply = sender.join().unwrap();
    match reply.outcome {
        Outcome::Rejected { code, .. } => assert_eq!(code, RejectCode::BackendUnavailable),
        other => panic!("{other:?}"),
    }
    assert_eq!(types(&rig.log("s1")), vec!["session_started", "message_sent", "interrupted", "session_ended"]);
}

#[test]
fn shutdown_ends_every_backend_and_what_they_say_afterwards_is_not_recorded() {
    let rig = Rig::new();
    rig.start("a");
    rig.start("b");
    rig.send("a", "quiet"); // a turn is running, so the end of a turn would be a valid thing to say
    let sink_a = rig.world.sinks.lock().unwrap()["a"].clone();
    let sink_b = rig.world.sinks.lock().unwrap()["b"].clone();
    let before = (rig.log("a"), rig.log("b"));
    assert_eq!(rig.world.count("stop"), 0);

    rig.sup.shutdown();
    assert_eq!(rig.world.count("stop"), 2, "both backends were told to stop");
    sink_a(BackendEvent::TurnEnded { ok: true, reason: None });
    sink_a(BackendEvent::Text("late".into()));
    sink_b(BackendEvent::Text("late".into()));
    sink_b(BackendEvent::Failed("late".into()));
    assert_eq!((rig.log("a"), rig.log("b")), before, "a stopped backend's last words are not written");
}

#[test]
fn dropping_the_supervisor_ends_its_backends() {
    let dir = Dir::new();
    let world = Arc::new(World::default());
    let sup = Supervisor::open(&dir.file(), Arc::new(Factory(world.clone())), clock()).unwrap();
    let lb = Loopback::new(&sup);
    for (n, id) in ["a", "b"].iter().enumerate() {
        lb.request(&json!({"v": 1, "id": n + 1, "command": {"type": "start_session", "session_id": id, "backend": "claude", "cwd": "C:/work"}}).to_string());
    }
    assert_eq!(world.count("stop"), 0);
    drop(lb);
    drop(sup);
    assert_eq!(world.count("stop"), 2, "nothing is left running behind the app");
}

#[test]
fn a_backend_that_finishes_starting_after_its_session_ended_is_stopped_and_not_kept() {
    let rig = Arc::new(Rig::new());
    let gate = Arc::new(Gate::default());
    *rig.world.start_gate.lock().unwrap() = Some(gate.clone());
    let starter = {
        let r = rig.clone();
        std::thread::spawn(move || r.call(json!({"type": "start_session", "session_id": "s1", "backend": "claude", "cwd": "C:/work"})))
    };
    gate.wait_until_entered();
    // the session is in the log and its backend is still starting: the owner ends it
    rig.ok(json!({"type": "end", "session_id": "s1"}));
    assert_eq!(rig.world.count("stop"), 0, "there was no backend yet to stop");
    gate.release();
    match starter.join().unwrap().outcome {
        Outcome::Rejected { code, .. } => assert_eq!(code, RejectCode::BackendUnavailable),
        other => panic!("{other:?}"),
    }
    assert_eq!(rig.world.calls_of("stop"), vec!["s1/stop".to_string()], "the backend that arrived late was stopped, not kept");
    assert_eq!(rig.state("s1"), Some(SessionState::Ended));
}

#[test]
fn an_old_backend_cannot_speak_between_the_resume_being_recorded_and_the_new_backend_arriving() {
    let rig = Arc::new(Rig::new());
    rig.start("s1");
    let first = rig.world.sinks.lock().unwrap()["s1"].clone();
    rig.ok(json!({"type": "suspend", "session_id": "s1"}));
    let gate = Arc::new(Gate::default());
    *rig.world.start_gate.lock().unwrap() = Some(gate.clone());
    let resumer = {
        let r = rig.clone();
        std::thread::spawn(move || r.call(json!({"type": "resume", "session_id": "s1"})))
    };
    gate.wait_until_entered();
    // `resumed` is in the log, the session is idle, and the new backend has not been handed over yet
    assert_eq!(rig.state("s1"), Some(SessionState::Idle));
    first(BackendEvent::Text("late".into()));
    first(BackendEvent::TurnEnded { ok: true, reason: None });
    first(BackendEvent::Failed("late".into()));
    gate.release();
    assert!(matches!(resumer.join().unwrap().outcome, Outcome::Ok { .. }));
    assert_eq!(types(&rig.log("s1")), vec!["session_started", "suspended", "resumed"], "what the old process said in that moment was not written");
    assert_eq!(rig.state("s1"), Some(SessionState::Idle));
}

#[test]
fn a_name_that_differs_only_in_case_is_the_same_session_name() {
    let rig = Rig::new();
    rig.start("Abc");
    for other in ["abc", "ABC", "aBc"] {
        assert_eq!(rig.refused(json!({"type": "start_session", "session_id": other, "backend": "claude", "cwd": "C:/work"})).0, RejectCode::SessionExists, "{other}");
    }
    rig.start("abd");
}

#[test]
fn names_a_windows_file_cannot_have_are_refused_and_names_that_only_look_like_them_are_not() {
    let rig = Rig::new();
    for bad in ["CON", "nul", "aux.txt", "COM1", "lpt9", "Com3.log", "a.", "a.."] {
        assert_eq!(rig.refused(json!({"type": "start_session", "session_id": bad, "backend": "claude", "cwd": "C:/work"})).0, RejectCode::MalformedRequest, "{bad}");
    }
    for fine in ["console", "com10", "lpt0", "a.b", "con-1", "nulled"] {
        rig.start(fine);
    }
}

#[test]
fn a_folder_a_backend_and_a_sender_have_a_size_and_no_control_characters_and_a_request_has_a_size() {
    let rig = Rig::new();
    let start = |backend: &str, cwd: &str| rig.refused(json!({"type": "start_session", "session_id": "s1", "backend": backend, "cwd": cwd})).0;
    let long = "x".repeat(4097);
    assert_eq!(start("claude", &long), RejectCode::MalformedRequest);
    assert_eq!(start(&long, "C:/work"), RejectCode::MalformedRequest);
    assert_eq!(start("claude", "C:/a\nb"), RejectCode::MalformedRequest);
    assert_eq!(start("cl\u{0}aude", "C:/work"), RejectCode::MalformedRequest);
    assert!(rig.sessions().is_empty());
    rig.ok(json!({"type": "start_session", "session_id": "s1", "backend": "claude", "cwd": "x".repeat(4096)}));
    assert_eq!(rig.refused(json!({"type": "send_message", "session_id": "s1", "from": long, "text": "x"})).0, RejectCode::MalformedRequest);
    assert_eq!(rig.refused(json!({"type": "send_message", "session_id": "s1", "from": "ow\tner", "text": "x"})).0, RejectCode::MalformedRequest);
    assert_eq!(rig.log("s1").len(), 1);

    // a request as text over its limit is refused before it is read, and has no number to answer with
    let huge = format!("{{\"v\":1,\"id\":3,\"command\":{{\"type\":\"list_sessions\"}},\"pad\":\"{}\"}}", "x".repeat(5 * 1024 * 1024));
    let response: Response = serde_json::from_str(&rig.lb.request(&huge)).unwrap();
    assert_eq!(response.id, 0);
    assert!(matches!(response.outcome, Outcome::Rejected { code: RejectCode::MalformedRequest, .. }));
}

#[test]
fn a_backend_that_sends_more_than_it_may_is_stopped_and_a_long_reason_is_cut() {
    let rig = Rig::new();
    rig.start("s1");
    rig.send("s1", "quiet");
    let sink = rig.world.sinks.lock().unwrap()["s1"].clone();
    sink(BackendEvent::Text("x".repeat(4 * 1024 * 1024 + 1)));
    assert_eq!(rig.state("s1"), Some(SessionState::Suspended));
    let log = rig.log("s1");
    assert_eq!(types(&log), vec!["session_started", "message_sent", "backend_failed"], "the oversized text was not stored");
    match &log[2].kind {
        EventKind::BackendFailed { reason } => assert!(reason.contains("larger than a backend may send"), "{reason}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(rig.world.count("stop"), 1);

    // a failure's reason is always recorded, cut to the field limit on a character boundary
    rig.ok(json!({"type": "resume", "session_id": "s1"}));
    let sink = rig.world.sinks.lock().unwrap()["s1"].clone();
    sink(BackendEvent::Failed("\u{e9}".repeat(10_000)));
    match &rig.log("s1").last().unwrap().kind {
        EventKind::BackendFailed { reason } => {
            assert!(reason.len() <= 4096 + " [cut]".len(), "{}", reason.len());
            assert!(reason.ends_with(" [cut]"));
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn two_copies_racing_to_begin_one_session_leave_one_and_a_log_that_replays() {
    for round in 0..20 {
        let dir = Dir::new();
        let a = Supervisor::open(&dir.file(), Arc::new(Factory(Arc::new(World::default()))), clock()).unwrap();
        let b = Supervisor::open(&dir.file(), Arc::new(Factory(Arc::new(World::default()))), clock()).unwrap();
        let barrier = Arc::new(std::sync::Barrier::new(2));
        let handles: Vec<_> = [a.clone(), b.clone()]
            .into_iter()
            .map(|s| {
                let barrier = barrier.clone();
                std::thread::spawn(move || {
                    barrier.wait();
                    let text = s.handle_json(&json!({"v": 1, "id": 1, "command": {"type": "start_session", "session_id": "race", "backend": "claude", "cwd": "C:/work"}}).to_string());
                    serde_json::from_str::<Response>(&text).unwrap().outcome
                })
            })
            .collect();
        let outcomes: Vec<Outcome> = handles.into_iter().map(|h| h.join().unwrap()).collect();
        let ok = outcomes.iter().filter(|o| matches!(o, Outcome::Ok { .. })).count();
        let exists = outcomes.iter().filter(|o| matches!(o, Outcome::Rejected { code: RejectCode::SessionExists, .. })).count();
        assert_eq!((ok, exists), (1, 1), "round {round}: one copy began it and the other was told it exists: {outcomes:?}");
        a.shutdown();
        b.shutdown();
        drop((a, b));
        let c = Supervisor::open(&dir.file(), Arc::new(Factory(Arc::new(World::default()))), clock()).unwrap();
        assert!(c.damaged().is_empty(), "round {round}: {:?}", c.damaged());
    }
}

#[test]
fn a_second_copy_that_suspends_a_running_session_stops_the_first_but_cannot_corrupt_the_log() {
    let dir = Dir::new();
    let world = Arc::new(World::default());
    let a = Supervisor::open(&dir.file(), Arc::new(Factory(world.clone())), clock()).unwrap();
    let lb = Loopback::new(&a);
    let call = |id: u64, command: Value| -> Response { serde_json::from_str(&lb.request(&json!({"v": 1, "id": id, "command": command}).to_string())).unwrap() };
    assert!(matches!(call(1, json!({"type": "start_session", "session_id": "s", "backend": "claude", "cwd": "C:/work"})).outcome, Outcome::Ok { .. }));

    // a second copy opens the same log and suspends what it finds open
    let b = Supervisor::open(&dir.file(), Arc::new(Factory(Arc::new(World::default()))), clock()).unwrap();
    assert!(b.damaged().is_empty());

    // the first, still believing the session is idle, tries to use it
    match call(2, json!({"type": "send_message", "session_id": "s", "from": "owner", "text": "hello"})).outcome {
        Outcome::Rejected { code, message } => {
            assert_eq!(code, RejectCode::LogUnavailable);
            assert!(message.contains("another writer"), "{message}");
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(world.count("send"), 0, "nothing was delivered on a picture the log no longer matched");
    assert_eq!(world.calls_of("stop"), vec!["s/stop".to_string()], "the first copy's backend was stopped");
    let damaged = a.damaged();
    assert_eq!(damaged.len(), 1);
    assert!(damaged[0].1.contains("another writer"), "{}", damaged[0].1);

    // and the log is whole: a third open reads it and the session is suspended, with the two events that happened
    b.shutdown();
    let c = Supervisor::open(&dir.file(), Arc::new(Factory(Arc::new(World::default()))), clock()).unwrap();
    assert!(c.damaged().is_empty(), "{:?}", c.damaged());
    let lb_c = Loopback::new(&c);
    let text = lb_c.request(&json!({"v": 1, "id": 1, "command": {"type": "replay", "session_id": "s", "after_seq": 0}}).to_string());
    let Outcome::Ok { events } = serde_json::from_str::<Response>(&text).unwrap().outcome else { panic!("{text}") };
    assert_eq!(types(&events), vec!["session_started", "suspended"]);
}

#[test]
fn an_error_from_a_backend_that_was_replaced_does_not_fail_the_one_that_replaced_it() {
    let rig = Arc::new(Rig::new());
    rig.start("s1");
    let sender = {
        let r = rig.clone();
        std::thread::spawn(move || r.call(json!({"type": "send_message", "session_id": "s1", "from": "owner", "text": "stuck-hard"})))
    };
    let deadline = Instant::now() + Duration::from_secs(10);
    while rig.world.count("send") == 0 {
        assert!(Instant::now() < deadline, "the message never reached the backend");
        std::thread::sleep(Duration::from_millis(5));
    }
    // the first backend says its turn is over (so the owner may suspend), the owner suspends and resumes, and a second backend runs
    let first = rig.world.sinks.lock().unwrap()["s1"].clone();
    first(BackendEvent::TurnEnded { ok: true, reason: None });
    rig.ok(json!({"type": "suspend", "session_id": "s1"}));
    rig.ok(json!({"type": "resume", "session_id": "s1"}));
    assert_eq!(rig.world.started.lock().unwrap().len(), 2);
    // now the old process dies under the send that is still waiting, and that send returns an error
    rig.world.hard_gate.release();
    match sender.join().unwrap().outcome {
        Outcome::Rejected { code, .. } => assert_eq!(code, RejectCode::BackendUnavailable, "the sender is told its message was not taken"),
        other => panic!("{other:?}"),
    }
    assert_eq!(types(&rig.log("s1")), vec!["session_started", "message_sent", "turn_ended", "suspended", "resumed"], "the old backend's error was not written against the new one");
    assert_eq!(rig.state("s1"), Some(SessionState::Idle));
    assert_eq!(rig.world.calls_of("stop"), vec!["s1/stop".to_string()], "only the first backend was stopped, by the suspend");
    rig.send("s1", "again");
    rig.wait_for("s1", SessionState::Idle);
}

#[test]
fn a_slow_start_that_finishes_after_a_newer_resume_does_not_fail_it() {
    let rig = Arc::new(Rig::new());
    rig.start("s1");
    rig.ok(json!({"type": "suspend", "session_id": "s1"}));
    let gate = Arc::new(Gate::default());
    *rig.world.start_gate.lock().unwrap() = Some(gate.clone());
    let slow = {
        let r = rig.clone();
        std::thread::spawn(move || r.call(json!({"type": "resume", "session_id": "s1"})))
    };
    gate.wait_until_entered();
    // while that start is still going, the owner suspends and resumes again; the second start is not held
    rig.ok(json!({"type": "suspend", "session_id": "s1"}));
    rig.ok(json!({"type": "resume", "session_id": "s1"}));
    gate.release();
    match slow.join().unwrap().outcome {
        Outcome::Rejected { code, .. } => assert_eq!(code, RejectCode::BackendUnavailable),
        other => panic!("{other:?}"),
    }
    assert_eq!(types(&rig.log("s1")), vec!["session_started", "suspended", "resumed", "suspended", "resumed"], "the slow start's refusal was not written against the second");
    assert_eq!(rig.state("s1"), Some(SessionState::Idle));
    assert_eq!(rig.world.count("stop"), 2, "the first backend (by the first suspend) and the one that arrived late; not the second");
    rig.send("s1", "hello");
    rig.wait_for("s1", SessionState::Idle);
}

#[test]
fn a_session_suspended_or_ended_while_its_backend_is_starting_does_not_keep_that_backend() {
    for how in ["suspend", "end"] {
        let rig = Arc::new(Rig::new());
        rig.start("s1");
        rig.ok(json!({"type": "suspend", "session_id": "s1"}));
        let gate = Arc::new(Gate::default());
        *rig.world.start_gate.lock().unwrap() = Some(gate.clone());
        let resumer = {
            let r = rig.clone();
            std::thread::spawn(move || r.call(json!({"type": "resume", "session_id": "s1"})))
        };
        gate.wait_until_entered();
        // `resumed` is in the log and the session is idle; the new backend has not been handed over yet
        assert_eq!(rig.state("s1"), Some(SessionState::Idle), "{how}");
        rig.ok(json!({"type": how, "session_id": "s1"}));
        gate.release();
        match resumer.join().unwrap().outcome {
            Outcome::Rejected { code, .. } => assert_eq!(code, RejectCode::BackendUnavailable, "{how}"),
            other => panic!("{how}: {other:?}"),
        }
        let (word, state) = if how == "end" { ("session_ended", SessionState::Ended) } else { ("suspended", SessionState::Suspended) };
        assert_eq!(types(&rig.log("s1")), vec!["session_started", "suspended", "resumed", word], "{how}");
        assert_eq!(rig.state("s1"), Some(state), "{how}");
        assert_eq!(rig.world.count("stop"), 2, "{how}: the first backend and the one that arrived late are both stopped, and nothing is left running");
    }
}

#[test]
fn every_name_windows_reserves_for_a_device_is_refused_in_any_case_and_with_any_extension() {
    let rig = Rig::new();
    let mut bases: Vec<String> = ["CON", "PRN", "AUX", "NUL"].iter().map(|s| s.to_string()).collect();
    for n in 1..=9 {
        bases.push(format!("COM{n}"));
        bases.push(format!("LPT{n}"));
    }
    assert_eq!(bases.len(), 22);
    for base in &bases {
        for name in [base.clone(), base.to_lowercase(), format!("{base}.txt")] {
            assert_eq!(rig.refused(json!({"type": "start_session", "session_id": name, "backend": "claude", "cwd": "C:/work"})).0, RejectCode::MalformedRequest, "{name}");
        }
    }
    assert!(rig.sessions().is_empty());
}

#[test]
fn a_failure_reason_is_cut_to_4096_bytes_on_a_character_boundary_wherever_it_comes_from() {
    let rig = Rig::new();
    rig.start("s1");
    let last_reason = |rig: &Rig| match &rig.log("s1").last().unwrap().kind {
        EventKind::BackendFailed { reason } => reason.clone(),
        EventKind::TurnEnded { reason: Some(reason), .. } => reason.clone(),
        other => panic!("{other:?}"),
    };
    let fail_with = |rig: &Rig, reason: String| {
        rig.send("s1", "quiet");
        let sink = rig.world.sinks.lock().unwrap()["s1"].clone();
        sink(BackendEvent::Failed(reason));
        let recorded = last_reason(rig);
        rig.ok(json!({"type": "resume", "session_id": "s1"}));
        recorded
    };
    // a reason of exactly the limit is kept whole, one byte more is cut
    let exact = "x".repeat(4096);
    assert_eq!(fail_with(&rig, exact.clone()), exact);
    let cut = fail_with(&rig, "x".repeat(4097));
    assert_eq!(cut, format!("{} [cut]", "x".repeat(4096)));
    // a three-byte character is cut before the one that would cross the limit (4095 bytes, 1365 characters)
    let wide = fail_with(&rig, "\u{20ac}".repeat(3000));
    assert_eq!(wide.len(), 4095 + " [cut]".len());
    assert_eq!(wide.chars().filter(|c| *c == '\u{20ac}').count(), 1365);
    // a turn that ended with a long reason
    rig.send("s1", "quiet");
    let sink = rig.world.sinks.lock().unwrap()["s1"].clone();
    sink(BackendEvent::TurnEnded { ok: false, reason: Some("\u{20ac}".repeat(3000)) });
    assert_eq!(last_reason(&rig).len(), 4095 + " [cut]".len(), "the reason of a turn that ended is cut too");
    // a send that failed, with the reason both in the log and in the refusal
    let (code, message) = rig.refused(json!({"type": "send_message", "session_id": "s1", "from": "owner", "text": "longfail"}));
    assert_eq!(code, RejectCode::BackendUnavailable);
    assert_eq!(message.len(), 4095 + " [cut]".len(), "the refusal carries the cut reason");
    assert_eq!(last_reason(&rig).len(), 4095 + " [cut]".len());
    // a backend that could not be started, named at the limit so that the reason is a little longer than the limit
    rig.world.fail_start.store(true, Ordering::SeqCst);
    let (code, message) = rig.refused(json!({"type": "start_session", "session_id": "s2", "backend": "x".repeat(4090), "cwd": "C:/work"}));
    assert_eq!(code, RejectCode::BackendUnavailable);
    assert_eq!(message.len(), 4096 + " [cut]".len());
    assert!(message.ends_with(" [cut]"));
}

#[test]
fn a_message_of_exactly_the_limit_is_accepted_and_one_byte_more_is_not() {
    let rig = Rig::new();
    rig.start("s1");
    // the stand-in stays silent for a message that begins "quiet", so the echo is not what is being measured
    let text = format!("quiet{}", "x".repeat(4 * 1024 * 1024 - "quiet".len()));
    assert_eq!(text.len(), 4 * 1024 * 1024);
    rig.send("s1", &text);
    assert_eq!(rig.state("s1"), Some(SessionState::Running));
    assert_eq!(rig.refused(json!({"type": "send_message", "session_id": "s1", "from": "owner", "text": format!("{text}x")})).0, RejectCode::MalformedRequest);
}

#[test]
fn an_approval_request_with_an_oversized_id_or_tool_is_a_rule_break_whichever_is_oversized_and_at_the_limit_it_is_not() {
    for (id, tool, broke) in [("r".repeat(4097), "Bash".to_string(), true), ("r1".to_string(), "t".repeat(4097), true), ("r".repeat(4096), "t".repeat(4096), false)] {
        let rig = Rig::new();
        rig.start("s1");
        rig.send("s1", "quiet");
        let sink = rig.world.sinks.lock().unwrap()["s1"].clone();
        sink(BackendEvent::ApprovalRequested { request_id: id.clone(), tool: tool.clone(), detail: None });
        if broke {
            assert_eq!(rig.state("s1"), Some(SessionState::Suspended), "id {} bytes, tool {} bytes", id.len(), tool.len());
            match &rig.log("s1").last().unwrap().kind {
                EventKind::BackendFailed { reason } => assert!(reason.contains("larger than a backend may send"), "{reason}"),
                other => panic!("{other:?}"),
            }
        } else {
            assert_eq!(rig.state("s1"), Some(SessionState::WaitingApproval), "at the limit it is a request like any other");
        }
    }
}

#[test]
fn a_field_with_a_mark_that_misleads_a_viewer_is_refused_and_the_marks_real_names_need_are_not() {
    let rig = Rig::new();
    // every family, at its ends: invisible or layout-changing characters that show nothing or change what is shown
    let refused = [
        '\u{200B}', '\u{00AD}', '\u{034F}', '\u{115F}', '\u{1160}', '\u{17B4}', '\u{17B5}', '\u{180B}', '\u{180E}', '\u{180F}', '\u{2028}', '\u{2029}', '\u{202A}', '\u{202E}', '\u{2060}', '\u{2064}', '\u{2066}', '\u{2069}', '\u{206A}',
        '\u{206F}', '\u{2800}', '\u{3164}', '\u{FFA0}', '\u{FE00}', '\u{FE0D}', '\u{FEFF}', '\u{FFF9}', '\u{FFFB}', '\u{E0001}', '\u{E0020}', '\u{E0041}', '\u{E007F}', '\u{E0100}', '\u{E01EF}',
    ];
    for mark in refused {
        for (backend, cwd) in [(format!("cl{mark}aude"), "C:/work".to_string()), ("claude".to_string(), format!("C:/w{mark}ork"))] {
            assert_eq!(rig.refused(json!({"type": "start_session", "session_id": "s1", "backend": backend, "cwd": cwd})).0, RejectCode::MalformedRequest, "{mark:?}");
        }
    }
    assert!(rig.sessions().is_empty(), "none of them started a session");
    // allowed, including the characters just outside each refused range
    let allowed = [
        '\u{200C}', '\u{200D}', '\u{200E}', '\u{200F}', '\u{061C}', '\u{FE0E}', '\u{FE0F}', '\u{202F}', '\u{2065}', '\u{2027}', '\u{2030}', '\u{180A}', '\u{FFF8}', '\u{FFFC}', '\u{E0000}', '\u{E0002}', '\u{E001F}', '\u{E0080}',
        '\u{E00FF}', '\u{E01F0}',
    ];
    let mut started = 0;
    for (n, fine) in allowed.into_iter().enumerate() {
        let reply = rig.call(json!({"type": "start_session", "session_id": format!("probe{n}"), "backend": format!("cl{fine}aude"), "cwd": "C:/work"}));
        assert!(matches!(reply.outcome, Outcome::Ok { .. }), "{fine:?} is allowed, so the session starts: {:?}", reply.outcome);
        started += 1;
    }
    assert_eq!(started, 20);
    // a Persian folder (zero-width non-joiner), an emoji family (zero-width joiners), a Hebrew folder (right-to-left mark), an emoji with its presentation selector
    for (n, folder) in ["C:/\u{646}\u{6cc}\u{200c}\u{6a9}\u{627}", "C:/\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}", "C:/\u{5e9}\u{5dc}\u{5d5}\u{5dd}\u{200F}", "C:/\u{2764}\u{FE0F}"].into_iter().enumerate() {
        rig.ok(json!({"type": "start_session", "session_id": format!("folder{n}"), "backend": "claude", "cwd": folder}));
    }
    rig.start("s9");
    assert_eq!(rig.refused(json!({"type": "send_message", "session_id": "s9", "from": "own\u{202E}er", "text": "x"})).0, RejectCode::MalformedRequest);
    assert_eq!(rig.refused(json!({"type": "send_message", "session_id": "s9", "from": "own\u{E0041}er", "text": "x"})).0, RejectCode::MalformedRequest, "a tag character carries text that is not shown");
    // ordinary non-ASCII text is fine
    rig.ok(json!({"type": "send_message", "session_id": "s9", "from": "propri\u{e9}taire", "text": "bonjour \u{1F600}"}));
}

#[test]
fn an_interrupt_or_an_approval_answer_the_backend_cannot_take_is_recorded_and_the_backend_stopped() {
    let rig = Rig::new();
    rig.start("s1");
    rig.send("s1", "quiet");
    rig.world.fail_interrupt.store(true, Ordering::SeqCst);
    let (code, message) = rig.refused(json!({"type": "interrupt", "session_id": "s1"}));
    assert_eq!(code, RejectCode::BackendUnavailable);
    assert!(message.contains("the interrupt could not be delivered"), "{message}");
    assert_eq!(types(&rig.log("s1")), vec!["session_started", "message_sent", "interrupted", "backend_failed"], "the interrupt was recorded first, then the failure");
    assert_eq!(rig.state("s1"), Some(SessionState::Suspended));
    assert_eq!(rig.world.calls_of("stop"), vec!["s1/stop".to_string()]);

    rig.world.fail_interrupt.store(false, Ordering::SeqCst);
    rig.start("s2");
    rig.send("s2", "ask:Bash");
    rig.wait_for("s2", SessionState::WaitingApproval);
    rig.world.fail_answer.store(true, Ordering::SeqCst);
    let (code, message) = rig.refused(json!({"type": "answer_approval", "session_id": "s2", "request_id": "req-1", "allow": true}));
    assert_eq!(code, RejectCode::BackendUnavailable);
    assert!(message.contains("the answer could not be written"), "{message}");
    assert_eq!(types(&rig.log("s2")).last().unwrap(), "backend_failed");
    assert_eq!(rig.state("s2"), Some(SessionState::Suspended));
    assert_eq!(rig.world.calls_of("stop"), vec!["s1/stop".to_string(), "s2/stop".to_string()]);
}

/// Not part of the suite: run by hand to measure the log's cost on this machine, with
/// `cargo test --release --test supervisor_core measure_the_cost -- --ignored --nocapture`, and `DC_MEASURE_OUT` naming
/// the file the raw timings (microseconds) are written to as JSON.
#[test]
#[ignore]
fn measure_the_cost() {
    let out = std::env::var("DC_MEASURE_OUT").expect("DC_MEASURE_OUT names the file to write");
    let micros = |t: Instant| t.elapsed().as_secs_f64() * 1e6;
    let text = "x".repeat(200);

    // one append at a time, each committed to disk before it returns, three times, each on a log of its own
    let mut fresh_runs = Vec::new();
    for _ in 0..3 {
        let dir = Dir::new();
        let mut log = EventLog::open(&dir.file()).unwrap();
        log.append("m", 1, &EventKind::SessionStarted { backend: "claude".into(), cwd: "C:/work".into(), agent_id: None, model: None }).unwrap();
        let mut appends = Vec::new();
        for n in 0..2000u64 {
            let t = Instant::now();
            log.append("m", 2 + n, &EventKind::MessageSent { from: "owner".into(), text: text.clone() }).unwrap();
            appends.push(micros(t));
        }
        fresh_runs.push(appends);
    }

    // a session that already holds 150,000 events (made in one transaction, not measured), then 2000 appends to it
    let kinds = [
        EventKind::SessionStarted { backend: "claude".into(), cwd: "C:/work".into(), agent_id: None, model: None },
        EventKind::MessageSent { from: "owner".into(), text: text.clone() },
        EventKind::AgentText { text: text.clone() },
        EventKind::TurnEnded { ok: true, reason: None },
    ];
    let fill = |path: &Path, sessions: &[(&str, u64)]| {
        let mut c = raw(path);
        let tx = c.transaction().unwrap();
        for (session, n) in sessions {
            for seq in 1..=*n {
                let kind = if seq == 1 { &kinds[0] } else { &kinds[1 + ((seq - 2) % 3) as usize] };
                tx.execute(
                    "INSERT INTO events (session_id, seq, v, at_ms, kind_json) VALUES (?1, ?2, 1, ?3, ?4)",
                    rusqlite::params![session, seq as i64, seq as i64, serde_json::to_string(kind).unwrap()],
                )
                .unwrap();
            }
        }
        tx.commit().unwrap();
    };
    let dir = Dir::new();
    EventLog::open(&dir.file()).unwrap();
    fill(&dir.file(), &[("long", 150_000)]);
    let mut log = EventLog::open(&dir.file()).unwrap();
    let mut long_appends = Vec::new();
    for n in 0..2000u64 {
        let t = Instant::now();
        log.append("long", 1, &EventKind::MessageSent { from: "owner".into(), text: text.clone() }).unwrap();
        long_appends.push(micros(t));
        let _ = n;
    }
    drop(log);

    // a log of 20,000 events in 11 sessions: ten of 1,000 and one of 10,000
    let dir = Dir::new();
    EventLog::open(&dir.file()).unwrap();
    let mut sessions: Vec<(String, u64)> = (0..10).map(|i| (format!("s{i}"), 1000)).collect();
    sessions.push(("big".to_string(), 10_000));
    let refs: Vec<(&str, u64)> = sessions.iter().map(|(s, n)| (s.as_str(), *n)).collect();
    fill(&dir.file(), &refs);
    let size = std::fs::metadata(dir.file()).unwrap().len();
    let t = Instant::now();
    let log = EventLog::open(&dir.file()).unwrap();
    let log_open = micros(t);
    let t = Instant::now();
    assert!(log.damaged_sessions().unwrap().is_empty());
    let damaged = micros(t);
    let t = Instant::now();
    assert_eq!(log.read("big", 0).unwrap().len(), 10000);
    let read_big = micros(t);
    drop(log);
    // the supervisor's own open: it reads and replays every session, and suspends the ones that were open (first time only)
    let mut supervisor_opens = Vec::new();
    for _ in 0..5 {
        let world = Arc::new(World::default());
        let t = Instant::now();
        let sup = Supervisor::open(&dir.file(), Arc::new(Factory(world)), clock()).unwrap();
        supervisor_opens.push(micros(t));
        assert_eq!(sup.damaged().len(), 0);
    }
    let report = json!({
        "note": "release build, this machine, one session of measuring; every figure is microseconds; the log is on the local disk with synchronous=FULL in WAL mode",
        "events_of_200_bytes_appended_one_at_a_time_three_runs_each_on_a_new_log": fresh_runs,
        "events_of_200_bytes_appended_to_a_session_of_150000": long_appends,
        "log_of_20000_events": {"file_bytes": size, "event_log_open_us": log_open, "damaged_sessions_us": damaged, "read_10000_event_session_us": read_big, "supervisor_open_us_first_then_four_more": supervisor_opens},
    });
    std::fs::write(&out, serde_json::to_string_pretty(&report).unwrap()).unwrap();
}

#[test]
fn a_request_the_backend_withdraws_is_in_the_log_and_nothing_waits_for_an_answer_any_more() {
    // the CLI withdrew a request and ended no turn and said no words: the log still showed the session waiting for it, and an
    // answer was recorded as an allow that did nothing (the close grader's finding, ADR 0018)
    let rig = Rig::new();
    rig.start("s1");
    rig.send("s1", "ask:Bash");
    rig.wait_for("s1", SessionState::WaitingApproval);
    let sink = rig.world.sinks.lock().unwrap()["s1"].clone();
    sink(BackendEvent::ApprovalWithdrawn { request_id: "req-1".into() });
    assert_eq!(rig.state("s1"), Some(SessionState::Running), "not suspended, and not still waiting");
    assert_eq!(rig.refused(json!({"type": "answer_approval", "session_id": "s1", "request_id": "req-1", "allow": true})).0, RejectCode::WrongState);
    assert_eq!(rig.world.count("answer"), 0);
    // said twice, it is the same withdrawal: the second finds nothing waiting and is dropped, and does not suspend the session
    sink(BackendEvent::ApprovalWithdrawn { request_id: "req-1".into() });
    assert_eq!(rig.state("s1"), Some(SessionState::Running));
    sink(BackendEvent::TurnEnded { ok: true, reason: None });
    assert_eq!(rig.state("s1"), Some(SessionState::Idle));
    assert_eq!(types(&rig.log("s1")), vec!["session_started", "message_sent", "agent_text", "approval_requested", "approval_withdrawn", "turn_ended"]);
}

#[test]
fn a_withdrawal_of_a_request_nothing_waits_for_any_more_is_dropped_and_changes_nothing() {
    // the owner answered, and then the backend says it withdrew the request: there is nothing to withdraw, and the log is not
    // refused for it (a refused event from a backend suspends the session)
    let rig = Rig::new();
    rig.start("s1");
    rig.send("s1", "ask:Bash");
    rig.wait_for("s1", SessionState::WaitingApproval);
    rig.ok(json!({"type": "answer_approval", "session_id": "s1", "request_id": "req-1", "allow": true}));
    let sink = rig.world.sinks.lock().unwrap()["s1"].clone();
    // the backend's own reply to the answer (it ends the turn) arrives on its own thread: wait for it before looking
    rig.wait_for("s1", SessionState::Idle);
    let before = types(&rig.log("s1"));
    sink(BackendEvent::ApprovalWithdrawn { request_id: "req-1".into() });
    assert_eq!(types(&rig.log("s1")), before, "the stale withdrawal changed the log");
    assert!(!before.contains(&"approval_withdrawn".to_string()) && !before.contains(&"backend_failed".to_string()), "{before:?}");
    assert_ne!(rig.state("s1"), Some(SessionState::Suspended), "the stale withdrawal suspended the session");
}

#[test]
fn a_withdrawal_of_another_request_than_the_one_that_waits_is_dropped() {
    let rig = Rig::new();
    rig.start("s1");
    rig.send("s1", "ask:Bash");
    rig.wait_for("s1", SessionState::WaitingApproval);
    let sink = rig.world.sinks.lock().unwrap()["s1"].clone();
    sink(BackendEvent::ApprovalWithdrawn { request_id: "some-other-request".into() });
    assert_eq!(rig.state("s1"), Some(SessionState::WaitingApproval), "the request that waits is still waited for");
    rig.ok(json!({"type": "answer_approval", "session_id": "s1", "request_id": "req-1", "allow": false}));
    assert_eq!(rig.world.count("answer"), 1);
}

struct Remember(Mutex<Vec<UsageReport>>);

impl UsageReporter for Remember {
    fn report(&self, report: &UsageReport) {
        self.0.lock().unwrap().push(report.clone());
    }
}

fn wait_for_reports(seen: &Mutex<Vec<UsageReport>>, n: usize) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while seen.lock().unwrap().len() < n {
        assert!(Instant::now() < deadline, "the writer was called {} times, not {n}", seen.lock().unwrap().len());
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_turn_that_reports_counts_is_handed_to_the_writer_and_one_that_does_not_is_not() {
    let rig = Rig::new();
    let seen = Arc::new(Remember(Mutex::new(Vec::new())));
    rig.sup.set_usage_reporter(seen.clone());
    rig.ok(json!({"type": "start_session", "session_id": "s1", "backend": "claude", "cwd": "C:/work", "model": "session-model"}));
    rig.send("s1", "quiet-turn");
    rig.wait_for("s1", SessionState::Running);
    let before = rig.log("s1").len();
    let sink = rig.world.sinks.lock().unwrap()["s1"].clone();
    sink(BackendEvent::UsageReported(TurnUsage { input_tokens: 3, output_tokens: 4, cache_creation_tokens: 0, cache_read_tokens: 1, model: Some("from-payload".into()) }));
    assert_eq!(rig.log("s1").len(), before, "a usage report is not a session-log event");
    sink(BackendEvent::TurnEnded { ok: true, reason: None });
    rig.wait_for("s1", SessionState::Idle);
    wait_for_reports(&seen.0, 1);
    let reports = seen.0.lock().unwrap().clone();
    assert_eq!(reports[0].provider, "claude");
    assert_eq!(reports[0].model, "from-payload");
    assert_eq!(reports[0].session_id, "s1");
    assert_eq!(reports[0].usage.input_tokens, 3);
    assert_eq!(reports[0].usage.cache_read_tokens, 1);

    rig.send("s1", "again");
    rig.wait_for("s1", SessionState::Idle);
    std::thread::sleep(Duration::from_millis(30));
    assert_eq!(seen.0.lock().unwrap().len(), 1, "a turn that sends no counts does not call the writer");

    sink(BackendEvent::UsageReported(TurnUsage { input_tokens: 9, output_tokens: 1, cache_creation_tokens: 0, cache_read_tokens: 0, model: None }));
    assert_eq!(rig.state("s1"), Some(SessionState::Idle), "counts reported while idle do not move the session");
    wait_for_reports(&seen.0, 2);
    assert_eq!(seen.0.lock().unwrap()[1].model, "session-model");

    rig.ok(json!({"type": "end", "session_id": "s1"}));
    sink(BackendEvent::UsageReported(TurnUsage { input_tokens: 8, output_tokens: 8, cache_creation_tokens: 0, cache_read_tokens: 0, model: None }));
    std::thread::sleep(Duration::from_millis(30));
    assert_eq!(seen.0.lock().unwrap().len(), 2, "a report from a session that has ended is dropped");
    let kinds = types(&rig.log("s1"));
    assert!(kinds.iter().any(|kind| kind == "turn_ended"));
    assert!(kinds.iter().all(|kind| kind != "usage_reported"));
}
