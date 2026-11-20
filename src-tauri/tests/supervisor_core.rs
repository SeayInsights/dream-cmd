// The session supervisor (ADR 0005, ADR 0006): it owns sessions, takes commands and gives events, and everything it
// does is in the log. These tests talk to it only through the loopback transport, which passes JSON text and nothing
// else, so a Rust-internal type cannot leak across the boundary unnoticed. The backend is a scripted stand-in; the log
// is a real SQLite file.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use dream_command_lib::supervisor::backend::{BackendEvent, BackendFactory, BackendSink, SessionBackend, StartSpec};
use dream_command_lib::supervisor::event_log::EventLog;
use dream_command_lib::supervisor::protocol::{Event, EventKind, Outcome, RejectCode, Response, SessionState, SessionSummary};
use dream_command_lib::supervisor::{Loopback, Supervisor};
use rusqlite::Connection;
use serde_json::{json, Value};

static NEXT: AtomicU32 = AtomicU32::new(0);

struct Dir(PathBuf);

impl Dir {
    fn new() -> Dir {
        let path = std::env::temp_dir().join(format!("dc-supervisor-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::SeqCst)));
        std::fs::create_dir_all(&path).unwrap();
        Dir(path)
    }
    fn file(&self) -> PathBuf {
        self.0.join("sessions.db")
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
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
    fn send(&mut self, text: &str) -> Result<(), String> {
        self.record(&format!("send:{text}"));
        if let Some(path) = self.world.log_path.lock().unwrap().clone() {
            let held = matches!(last_kind_in_log(&path, &self.session), Some(EventKind::MessageSent { text: t, .. }) if t == text);
            self.world.log_checks.lock().unwrap().push(held);
        }
        if text == "fail" {
            return Err("the pipe broke".to_string());
        }
        let events = if let Some(tool) = text.strip_prefix("ask:") {
            vec![BackendEvent::Text("working".into()), BackendEvent::ApprovalRequested { request_id: "req-1".into(), tool: tool.into() }]
        } else if text == "crash" {
            vec![BackendEvent::Failed("exited with code 1".into())]
        } else if text == "quiet" {
            vec![]
        } else {
            vec![BackendEvent::Text(format!("echo: {text}")), BackendEvent::TurnEnded { ok: true, reason: None }]
        };
        self.respond(events);
        Ok(())
    }
    fn answer_approval(&mut self, request_id: &str, allow: bool) -> Result<(), String> {
        self.record(&format!("answer:{request_id}:{allow}"));
        self.respond(vec![BackendEvent::Text(if allow { "approved" } else { "denied" }.into()), BackendEvent::TurnEnded { ok: true, reason: None }]);
        Ok(())
    }
    fn interrupt(&mut self) -> Result<(), String> {
        self.record("interrupt");
        Ok(())
    }
    fn stop(&mut self) {
        self.record("stop");
    }
}

impl BackendFactory for Factory {
    fn start(&self, spec: &StartSpec, sink: BackendSink) -> Result<Box<dyn SessionBackend>, String> {
        if self.0.fail_start.load(Ordering::SeqCst) || spec.backend == "missing" {
            return Err(format!("no backend called {}", spec.backend));
        }
        self.0.started.lock().unwrap().push(spec.clone());
        self.0.sinks.lock().unwrap().insert(spec.session_id.clone(), sink.clone());
        self.0.all_sinks.lock().unwrap().push((spec.session_id.clone(), sink.clone()));
        Ok(Box::new(Fake { world: self.0.clone(), session: spec.session_id.clone(), sink }))
    }
}

struct Rig {
    dir: Dir,
    world: Arc<World>,
    sup: Supervisor,
    lb: Loopback,
    ids: AtomicU64,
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
    assert_eq!(events[0].kind, EventKind::SessionStarted { backend: "claude".into(), cwd: "C:/work".into() });
    let sessions = rig.sessions();
    assert_eq!(sessions, vec![SessionSummary { session_id: "s1".into(), backend: "claude".into(), cwd: "C:/work".into(), state: SessionState::Idle, last_seq: 1 }]);
    let spec = rig.world.started.lock().unwrap().clone();
    assert_eq!(spec, vec![StartSpec { session_id: "s1".into(), backend: "claude".into(), cwd: "C:/work".into(), resume: false }]);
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
    rig.send("s-1_A.b", &"x".repeat(4 * 1024 * 1024));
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
    assert_eq!(rig.world.count("stop"), 1, "what is left of the process is ended");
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
        let start = EventKind::SessionStarted { backend: "claude".into(), cwd: "C:/work".into() };
        log.append("bad", 1, &start).unwrap();
        log.append("good", 2, &start).unwrap();
        // an event the rules do not allow after a start: the numbers are whole, the order is not
        log.append("bad", 3, &EventKind::TurnEnded { ok: true, reason: None }).unwrap();
        // and a session with a number missing
        log.append("holey", 4, &start).unwrap();
    }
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
    other.append("elsewhere", 1, &EventKind::SessionStarted { backend: "claude".into(), cwd: "C:/other".into() }).unwrap();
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

/// Not part of the suite: run by hand to measure the log's cost on this machine, with
/// `cargo test --release --test supervisor_core measure_the_cost -- --ignored --nocapture`, and `DC_MEASURE_OUT` naming
/// the file the raw timings (microseconds) are written to as JSON.
#[test]
#[ignore]
fn measure_the_cost() {
    let out = std::env::var("DC_MEASURE_OUT").expect("DC_MEASURE_OUT names the file to write");
    let micros = |t: Instant| t.elapsed().as_secs_f64() * 1e6;

    // one append at a time, each committed to disk before it returns
    let dir = Dir::new();
    let mut log = EventLog::open(&dir.file()).unwrap();
    log.append("m", 1, &EventKind::SessionStarted { backend: "claude".into(), cwd: "C:/work".into() }).unwrap();
    let text = "x".repeat(200);
    let mut appends = Vec::new();
    for n in 0..2000u64 {
        let t = Instant::now();
        log.append("m", 2 + n, &EventKind::MessageSent { from: "owner".into(), text: text.clone() }).unwrap();
        appends.push(micros(t));
    }
    drop(log);

    // a log of 10 sessions of 1000 events and one of 10000, made in one transaction (not measured), then opened
    let dir = Dir::new();
    {
        EventLog::open(&dir.file()).unwrap();
        let mut c = raw(&dir.file());
        let tx = c.transaction().unwrap();
        let mut count = 0u64;
        let mut put = |session: &str, n: u64| {
            let kinds = [
                EventKind::SessionStarted { backend: "claude".into(), cwd: "C:/work".into() },
                EventKind::MessageSent { from: "owner".into(), text: text.clone() },
                EventKind::AgentText { text: text.clone() },
                EventKind::TurnEnded { ok: true, reason: None },
            ];
            for seq in 1..=n {
                let kind = if seq == 1 { &kinds[0] } else { &kinds[1 + ((seq - 2) % 3) as usize] };
                tx.execute(
                    "INSERT INTO events (session_id, seq, v, at_ms, kind_json) VALUES (?1, ?2, 1, ?3, ?4)",
                    rusqlite::params![session, seq as i64, seq as i64, serde_json::to_string(kind).unwrap()],
                )
                .unwrap();
                count += 1;
            }
        };
        for i in 0..10 {
            put(&format!("s{i}"), 1000);
        }
        put("big", 10000);
        tx.commit().unwrap();
        assert_eq!(count, 20000);
    }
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
        "note": "release build, this machine, one run; every figure is microseconds; the log is on the local disk with synchronous=FULL in WAL mode",
        "events_of_200_bytes_appended_one_at_a_time": appends,
        "log_of_20000_events": {"file_bytes": size, "event_log_open_us": log_open, "damaged_sessions_us": damaged, "read_10000_event_session_us": read_big, "supervisor_open_us_first_then_four_more": supervisor_opens},
    });
    std::fs::write(&out, serde_json::to_string_pretty(&report).unwrap()).unwrap();
}
