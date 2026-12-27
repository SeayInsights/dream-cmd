//! The session supervisor (ADR 0005): sessions, their backends, and the one rule that everything that happens to a
//! session is in its log first.
//!
//! What it guarantees:
//! - **Log before delivery.** A message, an interrupt or an approval's answer is appended to the log before the backend
//!   is told. One that cannot be recorded is refused and never delivered, so the log never lacks something a backend acted on.
//! - **State comes from the log's rule.** A session's state is kept by applying `protocol::next_state` to each event as it
//!   is appended, and rebuilt by `protocol::replay` when the supervisor opens, so memory and log cannot disagree.
//! - **A stale picture cannot corrupt the log.** Every append says which event of the session it expects to follow; if
//!   another writer has added to the session since, the append is refused and the session is set aside (its backend
//!   stopped, its commands refused) until the supervisor is opened again and reads the log afresh. Two copies of the app
//!   on one log are still not supported (one supervisor per log file is not enforced), but they cannot make a log that
//!   replay refuses; they can stop each other's sessions.
//! - **Nothing starts behind the owner's back.** A session that was open when the app closed is suspended on the next
//!   open, not restarted; `Resume` starts a new process for it, told that it continues the session.
//! - **A backend is trusted only as far as the rules.** An event the state cannot take (text from an idle agent), or a
//!   field past its size, is a backend that has broken the rules: it is recorded as a failure, stopped, and the session
//!   suspended. What an old, replaced or stopped process still says is dropped, and so is its error: the generation of the
//!   current start decides, it advances (in `take_backend`) in the same critical section as the event that retires a
//!   backend, a start reads it in the same critical section as the event that asks for the backend, and a failure of an
//!   older start changes nothing.
//! - **A stuck backend can be ended.** Backends are called without any lock of the supervisor's held, `stop` is called
//!   directly and never waited on, and only message delivery keeps a per-session lock (so that the order in the log is
//!   the order a backend is told). `end`, `interrupt` and `suspend` do not wait behind a `send` that never returns.
//!
//! What it does not do (ADR 0017): sessions do share one lock across the log's append, so a log that another writer is
//! holding stalls every command for up to the busy timeout; there is no cap on warm sessions; nothing but the loopback
//! reaches it; a backend's environment is each backend's own work order.

use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::Value;

use super::approval::{ApprovalGate, ApprovalRequest, GateOutcome, Recheck};
use super::backend::{valid_model, BackendEvent, BackendFactory, BackendSink, SessionBackend, StartSpec};
use super::usage::{UsageReport, UsageReporter};
use super::event_log::{EventLog, LogError};
use super::protocol::{check_version, AlwaysScope, next_state, replay, Command, Event, EventKind, Outcome, RejectCode, ReplayError, Request, Response, SessionState, SessionSummary, PROTOCOL_VERSION};

/// The most text one message, or one piece of agent text, may carry. The log keeps whole events, and a backend reads a turn in one go.
pub const MAX_MESSAGE_BYTES: usize = 4 * 1024 * 1024;
/// The most a backend's name, a folder, a sender, a request id or a tool name may be. A failure's reason is cut to this.
pub const MAX_FIELD_BYTES: usize = 4096;
/// The most a request as text may be: a message at its limit and room for the rest of the request.
pub const MAX_REQUEST_BYTES: usize = MAX_MESSAGE_BYTES + 64 * 1024;
const MAX_ID_BYTES: usize = 128;
/// Names a Windows file cannot have, whatever follows the first dot.
const RESERVED_NAMES: [&str; 22] = [
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8", "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

pub type Clock = Arc<dyn Fn() -> u64 + Send + Sync>;

/// Milliseconds since 1970 by the system clock.
pub fn system_clock() -> Clock {
    Arc::new(|| SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0))
}

type Backend = Arc<dyn SessionBackend>;

struct Live {
    backend_name: String,
    cwd: String,
    agent_id: Option<String>,
    model: Option<String>,
    state: SessionState,
    last_seq: u64,
    /// Which start of this session's backend is the current one. An event from any other start is dropped.
    generation: u64,
    backend: Option<Backend>,
    pending_request: Option<String>,
    /// The tool the pending request is for.
    pending_tool: Option<String>,
    /// The argument shown with the pending tool. It is not written to the session log.
    pending_argument: Option<String>,
    /// The request an owner's answer is being recorded for: one answer at a time, so that two answers to one request are not both
    /// recorded (the second is refused until the first has failed or been delivered).
    claimed: Option<String>,
    /// How many messages the log holds for it: whether a conversation can be resumed.
    messages: u64,
    /// Gate decisions in the turn that has not ended yet. Cleared when the turn is reported or a new message starts.
    gate_notes: Vec<super::gate_report::GateDecision>,
}

struct Inner {
    log: EventLog,
    live: HashMap<String, Live>,
    /// Sessions in the order they began.
    order: Vec<String>,
    damaged: Vec<(String, String)>,
    subs: Vec<Sender<Event>>,
    clock: Clock,
    /// Backends taken from sessions that were set aside, to be stopped once the lock is released.
    pending_stops: Vec<Backend>,
}

struct Shared {
    inner: Mutex<Inner>,
    /// One lock per session, held only while a message is recorded and delivered, so the log's order is the delivery order.
    delivery_locks: Mutex<HashMap<String, Arc<Mutex<()>>>>,
    factory: Arc<dyn BackendFactory>,
    /// The approval gate, when there is one: with none, every request waits for the owner, as before the gate.
    gate: Option<Arc<dyn ApprovalGate>>,
    /// Where a turn's reported counts are written. None in a test that does not set one, and then no row is written.
    usage: Mutex<Option<Arc<dyn UsageReporter>>>,
    /// Where a turn's gate decisions are copied. None in a test that does not set one. The audit log is unchanged.
    gate_report: Mutex<Option<Arc<dyn super::gate_report::GateReporter>>>,
}

#[derive(Clone)]
pub struct Supervisor {
    shared: Arc<Shared>,
}

enum Rec {
    NotAllowed(String),
    Exists,
    Log(LogError),
    /// Another writer added to the session: it has been set aside.
    Conflict(String),
}

fn state_word(s: SessionState) -> &'static str {
    match s {
        SessionState::Idle => "idle",
        SessionState::Running => "running",
        SessionState::WaitingApproval => "waiting_approval",
        SessionState::Suspended => "suspended",
        SessionState::Ended => "ended",
    }
}

fn kind_word(kind: &EventKind) -> String {
    serde_json::to_value(kind).ok().and_then(|v| v.get("type").and_then(Value::as_str).map(str::to_string)).unwrap_or_else(|| "event".to_string())
}

fn rej(code: RejectCode, message: impl Into<String>) -> Outcome {
    Outcome::Rejected { code, message: message.into() }
}

fn log_rej(e: LogError) -> Outcome {
    rej(RejectCode::LogUnavailable, e.to_string())
}

/// A name that is safe as a key and as a file name on any platform the app runs on.
fn valid_session_id(id: &str) -> bool {
    if id.len() > MAX_ID_BYTES || id.ends_with('.') {
        return false;
    }
    if !id.chars().next().is_some_and(|c| c.is_ascii_alphanumeric()) || !id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')) {
        return false;
    }
    let stem = id.split('.').next().unwrap_or(id).to_ascii_uppercase();
    !RESERVED_NAMES.contains(&stem.as_str())
}

/// Characters that show nothing, or change how the text around them is shown, so that a viewer of the log would be misled
/// by them (a name that looks like another, a sentence hidden in a name). This is a list of ranges and not a property: a
/// character Unicode adds later passes until it is added here. The joiners, direction marks and emoji presentation
/// selectors that real names need are allowed: U+200C to U+200F (Persian, emoji sequences, Hebrew), U+061C (Arabic) and
/// U+FE0E and U+FE0F.
pub(crate) fn misleading(c: char) -> bool {
    matches!(
        c,
        '\u{200B}' // zero-width space
            | '\u{00AD}' // soft hyphen
            | '\u{034F}' // combining grapheme joiner
            | '\u{115F}' | '\u{1160}' // Hangul fillers
            | '\u{180E}' // Mongolian vowel separator
            | '\u{2028}' | '\u{2029}' // line and paragraph separators
            | '\u{202A}'..='\u{202E}' // bidirectional embeddings and overrides
            | '\u{2060}'..='\u{2064}' // word joiner and invisible operators
            | '\u{2066}'..='\u{206F}' // bidirectional isolates and the deprecated format controls
            | '\u{2800}' // braille pattern blank
            | '\u{3164}' | '\u{FFA0}' // Hangul fillers
            | '\u{FE00}'..='\u{FE0D}' // variation selectors, except the two emoji presentation selectors
            | '\u{FEFF}' // byte order mark
            | '\u{FFF9}'..='\u{FFFB}' // interlinear annotation
            | '\u{E0001}' | '\u{E0020}'..='\u{E007F}' // tag characters, which carry text that is not shown
            | '\u{E0100}'..='\u{E01EF}' // variation selectors supplement
    )
}

/// A field from a command: not empty, within its size, and no control characters and none of the `misleading` marks.
pub fn valid_field(text: &str) -> bool {
    !text.is_empty() && text.len() <= MAX_FIELD_BYTES && !text.chars().any(|c| c.is_control() || misleading(c))
}

/// Cuts a reason to the field limit, on a character boundary.
fn clip(mut text: String) -> String {
    if text.len() > MAX_FIELD_BYTES {
        let mut end = MAX_FIELD_BYTES;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
        text.push_str(" [cut]");
    }
    text
}

fn describe(e: &ReplayError) -> String {
    match e {
        ReplayError::Empty => "the session has no events".to_string(),
        ReplayError::Gap { expected, found } => format!("a number is missing: expected event {expected}, found {found}"),
        ReplayError::OutOfOrder { seq, state, event } => match state {
            Some(s) => format!("event {seq} ({event}) cannot follow a session that is {}", state_word(*s)),
            None => format!("event {seq} ({event}) cannot begin a session"),
        },
        ReplayError::MixedSessions { first, found } => format!("the events of {first} and {found} are mixed"),
    }
}

impl Inner {
    fn publish(&mut self, event: &Event) {
        self.subs.retain(|tx| tx.send(event.clone()).is_ok());
    }

    /// Appends `kind` to the session's log if the state allows it, and moves the state. The one place either happens.
    fn record(&mut self, session: &str, kind: EventKind) -> Result<Event, Rec> {
        let (after, last) = {
            let live = self.live.get(session).ok_or_else(|| Rec::NotAllowed("no such session".to_string()))?;
            let after = next_state(Some(live.state), &kind)
                .ok_or_else(|| Rec::NotAllowed(format!("{} is not possible while the session is {}", kind_word(&kind), state_word(live.state))))?;
            (after, live.last_seq)
        };
        let at = (self.clock)();
        let event = match self.log.append_after(session, last, at, &kind) {
            Ok(event) => event,
            Err(LogError::Conflict { found, .. }) => {
                let why = format!("another writer added to this session's log: it was at event {last} and is at {found}");
                self.set_aside(session, why.clone());
                return Err(Rec::Conflict(why));
            }
            Err(e) => return Err(Rec::Log(e)),
        };
        let live = self.live.get_mut(session).expect("the session was there a moment ago, under the same lock");
        live.state = after;
        live.last_seq = event.seq;
        match &kind {
            EventKind::ApprovalRequested { request_id, tool, detail } => {
                live.pending_request = Some(request_id.clone());
                live.pending_tool = Some(tool.clone());
                live.pending_argument = detail.clone();
                live.claimed = None;
            }
            EventKind::MessageSent { .. } => {
                live.messages += 1;
                live.gate_notes.clear();
            }
            EventKind::ApprovalDecided { allow, .. } => {
                let tool = live.pending_tool.clone().unwrap_or_else(|| "unknown".to_string());
                live.gate_notes.push(super::gate_report::decision(&tool, *allow, false));
            }
            EventKind::ApprovalAnswered { allow, .. } => {
                let tool = live.pending_tool.clone().unwrap_or_else(|| "unknown".to_string());
                live.gate_notes.push(super::gate_report::decision(&tool, *allow, true));
            }
            _ => {}
        }
        // a request is waited on only while the session waits for an approval: whatever ends that wait (an answer, a withdrawal, words, the
        // end of a turn or of a session, a failure of the backend, a suspension) ends it, by the state rule and not by a list of events
        if after != SessionState::WaitingApproval {
            live.pending_request = None;
            live.pending_tool = None;
            live.pending_argument = None;
            live.claimed = None;
        }
        self.publish(&event);
        Ok(event)
    }

    fn record_start(&mut self, session: &str, backend: &str, cwd: &str, agent_id: Option<String>, model: Option<String>) -> Result<Event, Rec> {
        let taken = |name: &String| name.eq_ignore_ascii_case(session);
        if self.live.keys().any(taken) || self.damaged.iter().any(|d| taken(&d.0)) {
            return Err(Rec::Exists);
        }
        let kind = EventKind::SessionStarted { backend: backend.to_string(), cwd: cwd.to_string(), agent_id: agent_id.clone(), model: model.clone() };
        let state = next_state(None, &kind).expect("a start can begin a session");
        let at = (self.clock)();
        // expecting the session not to exist: if another writer began it a moment ago, this one is refused, not doubled
        let event = match self.log.append_after(session, 0, at, &kind) {
            Ok(event) => event,
            Err(LogError::Conflict { .. }) => return Err(Rec::Exists),
            Err(e) => return Err(Rec::Log(e)),
        };
        self.live.insert(
            session.to_string(),
            Live { backend_name: backend.to_string(), cwd: cwd.to_string(), agent_id, model, state, last_seq: event.seq, generation: 0, backend: None, pending_request: None, pending_tool: None, pending_argument: None, claimed: None, messages: 0, gate_notes: Vec::new() },
        );
        self.order.push(session.to_string());
        self.publish(&event);
        Ok(event)
    }

    /// The generation of the start that the event just recorded (`session_started`, `resumed`) asks for. It is read here,
    /// in the same critical section as the event, and not later by whoever starts the backend: whatever comes of this
    /// start (an attach, an error) is judged against it, so anything that retires the session in between (a `suspend`, an
    /// `end`, a failure) makes it stale. Two starts never share a generation because every event that retires a backend
    /// advances it, in `take_backend`, and a session cannot start a backend again without one.
    fn start_generation(&self, session: &str) -> u64 {
        self.live.get(session).expect("the session was recorded a moment ago, under the same lock").generation
    }

    /// Takes the backend away from the session, so nothing more is delivered to it and what it still says is dropped: the
    /// generation advances here, in the same critical section as the event that retires the backend, and nowhere else.
    fn take_backend(&mut self, session: &str) -> Option<Backend> {
        let live = self.live.get_mut(session)?;
        live.generation += 1;
        live.backend.take()
    }

    /// A session the log can no longer be trusted for: its backend is stopped (once the lock is released), it is set aside
    /// and every command to it is refused until the supervisor is opened again and reads the log afresh.
    fn set_aside(&mut self, session: &str, why: String) {
        if let Some(backend) = self.take_backend(session) {
            self.pending_stops.push(backend);
        }
        self.live.remove(session);
        self.order.retain(|s| s != session);
        self.damaged.push((session.to_string(), why));
    }

    /// Why `kind` cannot be recorded for this session now, as a refusal; `None` when it can.
    fn gate(&self, session: &str, kind: &EventKind) -> Option<Outcome> {
        match self.live.get(session) {
            Some(live) => next_state(Some(live.state), kind)
                .is_none()
                .then(|| rej(RejectCode::WrongState, format!("{} is not possible while the session is {}", kind_word(kind), state_word(live.state)))),
            None => Some(self.missing(session)),
        }
    }

    fn missing(&self, session: &str) -> Outcome {
        match self.damaged.iter().find(|d| d.0 == session) {
            Some((_, why)) => rej(RejectCode::LogUnavailable, format!("the log of session {session} is damaged: {why}")),
            None => rej(RejectCode::UnknownSession, format!("no session called {session}")),
        }
    }
}

fn record_outcome(r: Result<Event, Rec>) -> Result<Event, Outcome> {
    r.map_err(|e| match e {
        Rec::NotAllowed(m) => rej(RejectCode::WrongState, m),
        Rec::Exists => rej(RejectCode::SessionExists, "a session with that name already exists"),
        Rec::Log(e) => log_rej(e),
        Rec::Conflict(m) => rej(RejectCode::LogUnavailable, m),
    })
}

fn session_of(c: &Command) -> Option<&str> {
    match c {
        Command::StartSession { session_id, .. }
        | Command::SendMessage { session_id, .. }
        | Command::Interrupt { session_id }
        | Command::AnswerApproval { session_id, .. }
        | Command::AllowAlways { session_id, .. }
        | Command::Suspend { session_id }
        | Command::Resume { session_id }
        | Command::End { session_id }
        | Command::Replay { session_id, .. } => Some(session_id),
        Command::ListSessions {} => None,
    }
}

impl Supervisor {
    /// Opens the log at `path` and rebuilds every session from it. A session that was open is suspended (no process
    /// outlived the app); one whose log breaks the rules is named in `damaged` and left alone.
    pub fn open(path: &std::path::Path, factory: Arc<dyn BackendFactory>, clock: Clock) -> Result<Supervisor, LogError> {
        Supervisor::open_with(path, factory, clock, None)
    }

    /// `open`, with the approval gate that decides every request a backend puts to the owner (ADR 0007 and 0019).
    pub fn open_with_gate(path: &std::path::Path, factory: Arc<dyn BackendFactory>, clock: Clock, gate: Arc<dyn ApprovalGate>) -> Result<Supervisor, LogError> {
        Supervisor::open_with(path, factory, clock, Some(gate))
    }

    fn open_with(path: &std::path::Path, factory: Arc<dyn BackendFactory>, clock: Clock, gate: Option<Arc<dyn ApprovalGate>>) -> Result<Supervisor, LogError> {
        let log = EventLog::open(path)?;
        let mut inner = Inner { log, live: HashMap::new(), order: Vec::new(), damaged: Vec::new(), subs: Vec::new(), clock, pending_stops: Vec::new() };
        let holes = inner.log.damaged_sessions()?;
        for session in inner.log.sessions()? {
            if holes.contains(&session) {
                inner.damaged.push((session, "a number is missing from the session's events".to_string()));
                continue;
            }
            let events = match inner.log.read(&session, 0) {
                Ok(events) => events,
                Err(e) => {
                    inner.damaged.push((session, e.to_string()));
                    continue;
                }
            };
            match replay(&events) {
                Ok(state) => {
                    let (backend_name, cwd, agent_id, model) = match &events[0].kind {
                        EventKind::SessionStarted { backend, cwd, agent_id, model } => (backend.clone(), cwd.clone(), agent_id.clone(), model.clone()),
                        _ => unreachable!("replay accepts a log only if it begins with a start"),
                    };
                    inner.live.insert(
                        session.clone(),
                        Live {
                            backend_name,
                            cwd,
                            agent_id,
                            model,
                            state,
                            last_seq: events.len() as u64,
                            generation: 0,
                            backend: None,
                            pending_request: None,
                            pending_tool: None,
                            pending_argument: if matches!(state, SessionState::WaitingApproval) {
                                events.iter().rev().find_map(|event| match &event.kind {
                                    EventKind::ApprovalRequested { detail, .. } => detail.clone(),
                                    _ => None,
                                })
                            } else {
                                None
                            },
                            claimed: None,
                            messages: events.iter().filter(|e| matches!(e.kind, EventKind::MessageSent { .. })).count() as u64,
                            gate_notes: Vec::new(),
                        },
                    );
                    inner.order.push(session);
                }
                Err(e) => inner.damaged.push((session, describe(&e))),
            }
        }
        let open: Vec<String> = inner.order.iter().filter(|s| matches!(inner.live[*s].state, SessionState::Idle | SessionState::Running | SessionState::WaitingApproval)).cloned().collect();
        for session in open {
            match inner.record(&session, EventKind::Suspended { reason: "the app was closed or restarted".to_string() }) {
                Ok(_) | Err(Rec::NotAllowed(_)) | Err(Rec::Exists) | Err(Rec::Conflict(_)) => {}
                Err(Rec::Log(e)) => inner.set_aside(&session, e.to_string()),
            }
        }
        Ok(Supervisor { shared: Arc::new(Shared { inner: Mutex::new(inner), delivery_locks: Mutex::new(HashMap::new()), factory, gate, usage: Mutex::new(None), gate_report: Mutex::new(None) }) })
    }

    /// The writer for counts a turn reports. The shipped app sets Dream Studio. A session with no writer keeps the turn and writes no usage row.
    pub fn set_usage_reporter(&self, reporter: Arc<dyn UsageReporter>) {
        *self.shared.usage.lock().unwrap_or_else(|e| e.into_inner()) = Some(reporter);
    }

    /// The writer for a turn's gate decisions. The audit log is still written by the gate before any allow.
    pub fn set_gate_reporter(&self, reporter: Arc<dyn super::gate_report::GateReporter>) {
        *self.shared.gate_report.lock().unwrap_or_else(|e| e.into_inner()) = Some(reporter);
    }

    /// Records the project's check after the turn, while the session is idle. A session that has moved on is left as it is.
    pub fn note_check(&self, session: &str, exit_code: Option<i32>, timed_out: bool) -> Result<(), String> {
        let mut inner = self.inner();
        match inner.record(session, EventKind::CheckRan { exit_code, timed_out }) {
            Ok(_) => Ok(()),
            Err(Rec::NotAllowed(why) | Rec::Conflict(why)) => Err(why),
            Err(Rec::Log(error)) => Err(error.to_string()),
            Err(Rec::Exists) => Err("the session was not there to record the check".into()),
        }
    }

    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.shared.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Stops the backends of sessions that were set aside. Called with no lock held, at the end of every command and
    /// every backend event.
    fn flush_stops(&self) {
        let stops = std::mem::take(&mut self.inner().pending_stops);
        for backend in stops {
            backend.stop();
        }
    }

    /// Every event the supervisor appends from now on, as it is appended, from commands and from backends alike. A
    /// reply to a command also carries the events that command appended when it succeeded, so a consumer tells them
    /// apart by `(session_id, seq)`.
    pub fn subscribe(&self) -> Receiver<Event> {
        let (tx, rx) = channel();
        self.inner().subs.push(tx);
        rx
    }

    /// Sessions whose log breaks the rules, has a number missing, was changed by another writer, or could not be
    /// written, with why. They are not listed and take no commands.
    pub fn damaged(&self) -> Vec<(String, String)> {
        self.inner().damaged.clone()
    }

    /// Ends every backend, at once, without waiting for any call in flight. The log keeps the sessions; the next open
    /// suspends them. Nothing a stopped backend says afterwards is recorded.
    pub fn shutdown(&self) {
        let backends: Vec<Backend> = {
            let mut inner = self.inner();
            let names: Vec<String> = inner.live.keys().cloned().collect();
            names.iter().filter_map(|n| inner.take_backend(n)).collect()
        };
        for backend in backends {
            backend.stop();
        }
    }

    fn delivery_lock(&self, session: &str) -> Arc<Mutex<()>> {
        self.shared.delivery_locks.lock().unwrap_or_else(|e| e.into_inner()).entry(session.to_string()).or_default().clone()
    }

    /// One request as text, one response as text: the boundary every transport uses.
    pub fn handle_json(&self, text: &str) -> String {
        let reject = |id: u64, code: RejectCode, message: String| {
            serde_json::to_string(&Response { v: PROTOCOL_VERSION, id, outcome: rej(code, message) }).expect("a response is always JSON")
        };
        if text.len() > MAX_REQUEST_BYTES {
            return reject(0, RejectCode::MalformedRequest, format!("a request is at most {MAX_REQUEST_BYTES} bytes"));
        }
        let value: Value = match serde_json::from_str(text) {
            Ok(v) => v,
            Err(e) => return reject(0, RejectCode::MalformedRequest, format!("not JSON: {e}")),
        };
        let id = value.get("id").and_then(Value::as_u64).unwrap_or(0);
        match value.get("v").and_then(Value::as_u64) {
            None => reject(id, RejectCode::MalformedRequest, "the request names no version".to_string()),
            Some(v) if v != u64::from(PROTOCOL_VERSION) => {
                reject(id, RejectCode::UnsupportedVersion, format!("version {v} is not supported; this is version {PROTOCOL_VERSION}"))
            }
            Some(_) => match serde_json::from_value::<Request>(value) {
                Ok(request) => serde_json::to_string(&self.handle(request)).expect("a response is always JSON"),
                Err(e) => reject(id, RejectCode::MalformedRequest, e.to_string()),
            },
        }
    }

    pub fn handle(&self, request: Request) -> Response {
        let outcome = match check_version(request.v) {
            Err(e) => rej(RejectCode::UnsupportedVersion, format!("{e:?}")),
            Ok(()) => self.execute(request.command),
        };
        Response { v: PROTOCOL_VERSION, id: request.id, outcome }
    }

    fn execute(&self, command: Command) -> Outcome {
        if let Some(session) = session_of(&command) {
            if !valid_session_id(session) {
                return rej(
                    RejectCode::MalformedRequest,
                    "a session name is 1 to 128 letters, digits, dots, dashes or underscores, begins with a letter or digit, does not end with a dot and is not a name Windows reserves for a device",
                );
            }
        }
        let outcome = match command {
            Command::ListSessions {} => self.list(),
            Command::Replay { session_id, after_seq } => self.replay(&session_id, after_seq),
            Command::StartSession { session_id, backend, cwd, agent_id, model } => self.start_session(session_id, backend, cwd, agent_id, model),
            Command::SendMessage { session_id, from, text } => self.send_message(&session_id, from, text),
            Command::Interrupt { session_id } => self.interrupt(&session_id),
            Command::AnswerApproval { session_id, request_id, allow } => self.answer_approval(&session_id, &request_id, allow),
            Command::AllowAlways { session_id, request_id, scope } => self.allow_always(&session_id, &request_id, scope),
            Command::Suspend { session_id } => self.suspend(&session_id),
            Command::Resume { session_id } => self.resume(&session_id),
            Command::End { session_id } => self.end(&session_id),
        };
        self.flush_stops();
        outcome
    }

    fn list(&self) -> Outcome {
        let inner = self.inner();
        let sessions = inner
            .order
            .iter()
            .filter_map(|s| inner.live.get(s).map(|l| SessionSummary { session_id: s.clone(), backend: l.backend_name.clone(), cwd: l.cwd.clone(), state: l.state, last_seq: l.last_seq, agent_id: l.agent_id.clone(), model: l.model.clone() }))
            .collect();
        Outcome::Sessions { sessions }
    }

    fn replay(&self, session: &str, after_seq: u64) -> Outcome {
        let inner = self.inner();
        if !inner.live.contains_key(session) && !inner.damaged.iter().any(|d| d.0 == session) {
            return inner.missing(session);
        }
        match inner.log.read(session, after_seq) {
            Ok(events) => Outcome::Ok { events },
            Err(e) => log_rej(e),
        }
    }

    fn sink_for(&self, session: &str, generation: u64) -> BackendSink {
        let weak: Weak<Shared> = Arc::downgrade(&self.shared);
        let session = session.to_string();
        Arc::new(move |event| {
            if let Some(shared) = weak.upgrade() {
                Supervisor { shared }.on_backend_event(&session, generation, event);
            }
        })
    }

    /// Starts a backend for the session, as the start `generation` (from `start_generation`). The lock on the supervisor
    /// is not held while the process starts. If the session is no longer at that generation when the backend has started,
    /// it was ended, suspended or replaced meanwhile, and the backend is stopped and not kept.
    fn launch(&self, session: &str, generation: u64, resume: bool) -> Result<(), String> {
        let spec = {
            let inner = self.inner();
            let live = inner.live.get(session).ok_or_else(|| "no such session".to_string())?;
            // a model comes from the start command, which is checked, and from the log, which a hand-edited file could make say anything:
            // one that is not a name never reaches a command line
            if live.model.as_deref().is_some_and(|m| !valid_model(m)) {
                return Err("the model this session was started with is not a name (the log was changed by something else?), so no backend is started for it".to_string());
            }
            StartSpec { session_id: session.to_string(), backend: live.backend_name.clone(), cwd: live.cwd.clone(), resume, had_messages: live.messages > 0, agent_id: live.agent_id.clone(), model: live.model.clone() }
        };
        let sink = self.sink_for(session, generation);
        let backend: Backend = self.shared.factory.start(&spec, sink)?;
        let mut inner = self.inner();
        match inner.live.get_mut(session) {
            Some(live) if live.generation == generation => {
                live.backend = Some(backend);
                Ok(())
            }
            _ => {
                drop(inner);
                backend.stop();
                Err("the session ended, was suspended or was replaced, or its backend failed, while its backend was starting".to_string())
            }
        }
    }

    /// The backend of start `generation` could not be started or told something: record why, stop it, and say so. If the
    /// session has moved on since (suspended and resumed, ended, a newer start), the error is that of a backend nobody is
    /// listening to any more: it is reported to the caller and changes nothing, so it cannot fail the backend that replaced it.
    fn backend_error(&self, session: &str, generation: u64, reason: String) -> Outcome {
        let reason = clip(reason);
        let taken = {
            let mut inner = self.inner();
            if !matches!(inner.live.get(session), Some(live) if live.generation == generation) {
                return rej(RejectCode::BackendUnavailable, reason);
            }
            let _ = inner.record(session, EventKind::BackendFailed { reason: reason.clone() });
            inner.take_backend(session)
        };
        if let Some(b) = taken {
            b.stop();
        }
        rej(RejectCode::BackendUnavailable, reason)
    }

    fn start_session(&self, session_id: String, backend: String, cwd: String, agent_id: Option<String>, model: Option<String>) -> Outcome {
        if !valid_field(&backend) || !valid_field(&cwd) {
            return rej(RejectCode::MalformedRequest, format!("a session needs a backend and a folder, each 1 to {MAX_FIELD_BYTES} bytes with no control characters or invisible formatting marks"));
        }
        if agent_id.as_deref().is_some_and(|a| !valid_field(a)) {
            return rej(RejectCode::MalformedRequest, format!("an agent is named by 1 to {MAX_FIELD_BYTES} bytes with no control characters or invisible formatting marks"));
        }
        if model.as_deref().is_some_and(|m| !valid_model(m)) {
            return rej(RejectCode::MalformedRequest, "a model is a name: 1 to 128 letters, digits and . - _ : [ ] /, not starting with -; leave it out for the backend's own default");
        }
        let (event, generation) = {
            let mut inner = self.inner();
            match record_outcome(inner.record_start(&session_id, &backend, &cwd, agent_id, model)) {
                Ok(e) => (e, inner.start_generation(&session_id)),
                Err(o) => return o,
            }
        };
        match self.launch(&session_id, generation, false) {
            Ok(()) => Outcome::Ok { events: vec![event] },
            Err(reason) => self.backend_error(&session_id, generation, reason),
        }
    }

    fn send_message(&self, session: &str, from: String, text: String) -> Outcome {
        if !valid_field(&from) || text.is_empty() {
            return rej(RejectCode::MalformedRequest, format!("a message needs a sender (1 to {MAX_FIELD_BYTES} bytes, no control characters or invisible formatting marks) and some text"));
        }
        if text.len() > MAX_MESSAGE_BYTES {
            return rej(RejectCode::MalformedRequest, format!("a message is at most {MAX_MESSAGE_BYTES} bytes"));
        }
        // held while the message is recorded and delivered, so the log's order is the order the backend is told; nothing
        // else takes it, so `end`, `interrupt` and `suspend` are not held up by a delivery that does not return
        let lock = self.delivery_lock(session);
        let _in_order = lock.lock().unwrap_or_else(|e| e.into_inner());
        let kind = EventKind::MessageSent { from, text: text.clone() };
        let (event, backend, generation) = {
            let mut inner = self.inner();
            if let Some(refusal) = inner.gate(session, &kind) {
                return refusal;
            }
            let Some(backend) = inner.live[session].backend.clone() else {
                return rej(RejectCode::BackendUnavailable, "the session's backend is not running");
            };
            let generation = inner.live[session].generation;
            match record_outcome(inner.record(session, kind)) {
                Ok(e) => (e, backend, generation),
                Err(o) => return o,
            }
        };
        match backend.send(&text) {
            Ok(()) => Outcome::Ok { events: vec![event] },
            Err(reason) => self.backend_error(session, generation, reason),
        }
    }

    fn interrupt(&self, session: &str) -> Outcome {
        let (event, backend, generation) = {
            let mut inner = self.inner();
            if let Some(refusal) = inner.gate(session, &EventKind::Interrupted {}) {
                return refusal;
            }
            let Some(backend) = inner.live[session].backend.clone() else {
                return rej(RejectCode::BackendUnavailable, "the session's backend is not running");
            };
            let generation = inner.live[session].generation;
            match record_outcome(inner.record(session, EventKind::Interrupted {})) {
                Ok(e) => (e, backend, generation),
                Err(o) => return o,
            }
        };
        match backend.interrupt() {
            Ok(()) => Outcome::Ok { events: vec![event] },
            Err(reason) => self.backend_error(session, generation, reason),
        }
    }

    /// Claims the approval the session is waiting on for one answer: what the gate needs to know about it, or why there is none. A
    /// request whose answer is already being recorded is refused (one answer for one request), and the claim is given back by
    /// `release` when the answer fails, and is over with the request when it is delivered.
    fn claim_request(&self, session: &str, request_id: &str) -> Result<ApprovalRequest, Outcome> {
        let mut inner = self.inner();
        if !inner.live.contains_key(session) {
            return Err(inner.missing(session));
        }
        let live = inner.live.get_mut(session).expect("checked above, under the same lock");
        let waiting = match (live.pending_request.as_deref(), live.pending_tool.as_deref()) {
            (Some(pending), Some(tool)) if pending == request_id => tool.to_string(),
            _ => return Err(rej(RejectCode::WrongState, format!("no approval is waiting with the id {request_id}"))),
        };
        if live.claimed.as_deref() == Some(request_id) {
            return Err(rej(RejectCode::WrongState, format!("an answer to the approval {request_id} is already being recorded, so this one was not taken")));
        }
        live.claimed = Some(request_id.to_string());
        Ok(ApprovalRequest { session_id: session.to_string(), cwd: live.cwd.clone(), request_id: request_id.to_string(), tool: waiting, argument: live.pending_argument.clone() })
    }

    /// The approval a session waits on, for reading only: no claim is made and nothing is recorded. None when no approval waits with that id.
    pub fn pending_approval(&self, session: &str, request_id: &str) -> Option<ApprovalRequest> {
        let inner = self.inner();
        let live = inner.live.get(session)?;
        match (live.pending_request.as_deref(), live.pending_tool.as_deref()) {
            (Some(pending), Some(tool)) if pending == request_id => Some(ApprovalRequest { session_id: session.to_string(), cwd: live.cwd.clone(), request_id: request_id.to_string(), tool: tool.to_string(), argument: live.pending_argument.clone() }),
            _ => None,
        }
    }

    /// Gives the claim back: the answer was refused or failed, and the approval is waiting for another.
    fn release(&self, session: &str, request_id: &str) {
        if let Some(live) = self.inner().live.get_mut(session) {
            if live.claimed.as_deref() == Some(request_id) {
                live.claimed = None;
            }
        }
    }

    fn answer_approval(&self, session: &str, request_id: &str, allow: bool) -> Outcome {
        let Some(gate) = self.shared.gate.clone() else {
            return self.deliver_answer(session, request_id, EventKind::ApprovalAnswered { request_id: request_id.to_string(), allow }, allow);
        };
        let request = match self.claim_request(session, request_id) {
            Ok(request) => request,
            Err(refusal) => return refusal,
        };
        let outcome = self.answer_claimed(&*gate, &request, allow);
        if !matches!(outcome, Outcome::Ok { .. }) {
            self.release(session, request_id);
        }
        outcome
    }

    fn answer_claimed(&self, gate: &dyn ApprovalGate, request: &ApprovalRequest, allow: bool) -> Outcome {
        // an allow is decided again by the gate, from the rules as they are now: it is not delivered for a request that is denied now
        if allow {
            if let Recheck::Denied { why } = gate.recheck(request) {
                return rej(RejectCode::WrongState, format!("the gate now denies this request ({why}), so the allow was not given and the approval keeps waiting; answer it with a deny to end it"));
            }
        }
        // recorded in the audit log before it is delivered; an allow that cannot be recorded is refused, a deny is not
        if let Err(why) = gate.record_owner_answer(request, allow) {
            if allow {
                return rej(RejectCode::LogUnavailable, format!("the audit log is unavailable ({why}), so the approval was not given and keeps waiting"));
            }
        }
        self.deliver_answer(&request.session_id, &request.request_id, EventKind::ApprovalAnswered { request_id: request.request_id.clone(), allow }, allow)
    }

    /// The owner's "allow always": the rule is recorded and kept by the gate first, and then the approval is allowed.
    fn allow_always(&self, session: &str, request_id: &str, scope: AlwaysScope) -> Outcome {
        let Some(gate) = self.shared.gate.clone() else {
            return rej(RejectCode::WrongState, "there is no approval gate, so there is nowhere to keep a rule");
        };
        let request = match self.claim_request(session, request_id) {
            Ok(request) => request,
            Err(refusal) => return refusal,
        };
        let outcome = self.allow_always_claimed(&*gate, &request, scope);
        if !matches!(outcome, Outcome::Ok { .. }) {
            self.release(session, request_id);
        }
        outcome
    }

    fn allow_always_claimed(&self, gate: &dyn ApprovalGate, request: &ApprovalRequest, scope: AlwaysScope) -> Outcome {
        // an allow always is an allow: it is decided again first, and one that is refused keeps no rule
        if let Recheck::Denied { why } = gate.recheck(request) {
            return rej(RejectCode::WrongState, format!("the gate now denies this request ({why}), so no rule was kept, the allow was not given and the approval keeps waiting; answer it with a deny to end it"));
        }
        if let Err(why) = gate.allow_always(request, scope) {
            return rej(RejectCode::LogUnavailable, format!("the rule was not kept and the approval keeps waiting: {why}"));
        }
        if let Err(why) = gate.record_owner_answer(request, true) {
            // the rule is kept and recorded; this one answer cannot be, so it is not given, and the next request is decided by the rule
            return rej(RejectCode::LogUnavailable, format!("the rule was kept, but this answer could not be recorded ({why}), so it was not given and the approval keeps waiting"));
        }
        self.deliver_answer(&request.session_id, &request.request_id, EventKind::ApprovalAnswered { request_id: request.request_id.clone(), allow: true }, true)
    }

    /// Records an answer to the waiting approval in the session's log and then tells the backend (log before delivery).
    fn deliver_answer(&self, session: &str, request_id: &str, kind: EventKind, allow: bool) -> Outcome {
        let (event, backend, generation) = {
            let mut inner = self.inner();
            if let Some(refusal) = inner.gate(session, &kind) {
                return refusal;
            }
            if inner.live[session].pending_request.as_deref() != Some(request_id) {
                return rej(RejectCode::WrongState, format!("no approval is waiting with the id {request_id}"));
            }
            let Some(backend) = inner.live[session].backend.clone() else {
                return rej(RejectCode::BackendUnavailable, "the session's backend is not running");
            };
            let generation = inner.live[session].generation;
            match record_outcome(inner.record(session, kind)) {
                Ok(e) => (e, backend, generation),
                Err(o) => return o,
            }
        };
        match backend.answer_approval(request_id, allow) {
            Ok(()) => Outcome::Ok { events: vec![event] },
            Err(reason) => self.backend_error(session, generation, reason),
        }
    }

    /// Asks the gate about a request the log now holds, on a thread of its own (the gate writes to disk, and the backend's
    /// reader must not wait for it), and does what it says. A request the gate leaves to the owner stays waiting.
    fn consult_gate(&self, gate: Arc<dyn ApprovalGate>, request: ApprovalRequest, generation: u64) {
        let supervisor = self.clone();
        let spawned = std::thread::Builder::new().name("approval-gate".into()).spawn(move || {
            let outcome = gate.on_request(&request);
            if let GateOutcome::Answer { allow, by, audit_unavailable } = outcome {
                // an old process's request is not answered for the new one: the generation of the start decides
                let current = supervisor.inner().live.get(&request.session_id).is_some_and(|l| l.generation == generation);
                if current {
                    let kind = EventKind::ApprovalDecided { request_id: request.request_id.clone(), allow, by, audit_unavailable: audit_unavailable.is_some() };
                    let _ = supervisor.deliver_answer(&request.session_id, &request.request_id, kind, allow);
                    supervisor.flush_stops();
                }
            }
        });
        // with no thread to decide on, the request waits for the owner, which is what the supervisor did before there was a gate
        let _ = spawned;
    }

    fn suspend(&self, session: &str) -> Outcome {
        let (event, taken) = {
            let mut inner = self.inner();
            let kind = EventKind::Suspended { reason: "suspended on request".to_string() };
            if let Some(refusal) = inner.gate(session, &kind) {
                return refusal;
            }
            if inner.live[session].state != SessionState::Idle {
                return rej(RejectCode::WrongState, format!("only an idle session is suspended; this one is {}", state_word(inner.live[session].state)));
            }
            match record_outcome(inner.record(session, kind)) {
                Ok(e) => (e, inner.take_backend(session)),
                Err(o) => return o,
            }
        };
        if let Some(b) = taken {
            b.stop();
        }
        Outcome::Ok { events: vec![event] }
    }

    fn resume(&self, session: &str) -> Outcome {
        let (event, generation) = {
            let mut inner = self.inner();
            if let Some(refusal) = inner.gate(session, &EventKind::Resumed {}) {
                return refusal;
            }
            match record_outcome(inner.record(session, EventKind::Resumed {})) {
                Ok(e) => (e, inner.start_generation(session)),
                Err(o) => return o,
            }
        };
        match self.launch(session, generation, true) {
            Ok(()) => Outcome::Ok { events: vec![event] },
            Err(reason) => self.backend_error(session, generation, reason),
        }
    }

    fn end(&self, session: &str) -> Outcome {
        let (event, taken) = {
            let mut inner = self.inner();
            let kind = EventKind::SessionEnded { reason: "ended on request".to_string() };
            if let Some(refusal) = inner.gate(session, &kind) {
                return refusal;
            }
            match record_outcome(inner.record(session, kind)) {
                Ok(e) => (e, inner.take_backend(session)),
                Err(o) => return o,
            }
        };
        if let Some(b) = taken {
            b.stop();
        }
        Outcome::Ok { events: vec![event] }
    }

    /// What a backend reports, on whatever thread it reports it.
    fn on_backend_event(&self, session: &str, generation: u64, event: BackendEvent) {
        if let BackendEvent::UsageReported(usage) = &event {
            self.report_usage(session, generation, usage);
            return;
        }
        let mut consult: Option<(Arc<dyn ApprovalGate>, ApprovalRequest, u64)> = None;
        let mut gate_copy: Option<super::gate_report::GateReport> = None;
        let profile_gate = self.shared.gate.clone();
        let to_stop = {
            let mut inner = self.inner();
            let current = match inner.live.get(session) {
                Some(live) if live.generation == generation => live.state,
                _ => return, // an old process, a stopped one, or a session that is over
            };
            if let BackendEvent::ApprovalWithdrawn { request_id } = &event {
                // a request that nothing waits for any more (the owner answered it, or the turn ended) has nothing to withdraw
                if inner.live[session].pending_request.as_deref() != Some(request_id.as_str()) {
                    return;
                }
            }
            let full_argument = match &event {
                BackendEvent::ApprovalRequested { detail, .. } => detail.clone(),
                _ => None,
            };
            let (kind, ends_backend) = match event {
                BackendEvent::Text(text) => (EventKind::AgentText { text }, false),
                BackendEvent::ToolUsed { tool, summary, file } => (EventKind::ToolUsed { tool: clip(tool), summary: summary.map(clip), file: file.map(clip) }, false),
                BackendEvent::TurnEnded { ok, reason } => (EventKind::TurnEnded { ok, reason: reason.map(clip) }, false),
                BackendEvent::UsageReported(_) => unreachable!("a usage report returns before the session log"),
                BackendEvent::ApprovalRequested { request_id, tool, detail } => (EventKind::ApprovalRequested { request_id, tool, detail: detail.map(clip) }, false),
                BackendEvent::ApprovalWithdrawn { request_id } => (EventKind::ApprovalWithdrawn { request_id }, false),
                BackendEvent::Failed(reason) => (EventKind::BackendFailed { reason: clip(reason) }, true),
            };
            let too_big = match &kind {
                EventKind::AgentText { text } => text.len() > MAX_MESSAGE_BYTES,
                EventKind::ApprovalRequested { request_id, tool, .. } => request_id.len() > MAX_FIELD_BYTES || tool.len() > MAX_FIELD_BYTES,
                _ => false,
            };
            let recorded = if too_big {
                Err(Rec::NotAllowed(format!("{} is larger than a backend may send", kind_word(&kind))))
            } else {
                inner.record(session, kind.clone())
            };
            if let (Ok(_), EventKind::TurnEnded { .. }) = (&recorded, &kind) {
                if let Some(live) = inner.live.get_mut(session) {
                    if !live.gate_notes.is_empty() {
                        let profile = profile_gate.as_ref().and_then(|gate| gate.profile_word(session));
                        gate_copy = Some(super::gate_report::GateReport {
                            session_id: session.to_string(),
                            cwd: live.cwd.clone(),
                            project_id: None,
                            profile,
                            decisions: std::mem::take(&mut live.gate_notes),
                        });
                    }
                }
            }
            if let (Ok(_), EventKind::ApprovalRequested { request_id, tool, .. }, Some(gate)) = (&recorded, &kind, self.shared.gate.clone()) {
                if let Some(live) = inner.live.get_mut(session) {
                    live.pending_argument = full_argument.clone();
                }
                let request = ApprovalRequest { session_id: session.to_string(), cwd: inner.live[session].cwd.clone(), request_id: request_id.clone(), tool: tool.clone(), argument: full_argument };
                consult = Some((gate, request, generation));
            }
            match recorded {
                Ok(_) if ends_backend => inner.take_backend(session),
                Ok(_) | Err(Rec::Exists) | Err(Rec::Conflict(_)) => None,
                Err(Rec::NotAllowed(why)) => {
                    let reason = if too_big { format!("{why} (the session was {})", state_word(current)) } else { format!("unexpected {} from the backend while the session was {}", kind_word(&kind), state_word(current)) };
                    let _ = inner.record(session, EventKind::BackendFailed { reason: clip(reason) });
                    inner.take_backend(session)
                }
                Err(Rec::Log(e)) => {
                    // what the backend did cannot be recorded, so the session is set aside rather than carried on without a record
                    inner.set_aside(session, format!("the log could not be written: {e}"));
                    None
                }
            }
        };
        if let Some(backend) = to_stop {
            backend.stop();
        }
        if let Some((gate, request, generation)) = consult {
            self.consult_gate(gate, request, generation);
        }
        if let Some(report) = gate_copy {
            self.report_gate(report);
        }
        self.flush_stops();
    }

    /// Hands this turn's decisions to the Studio copy, off the session lock. An empty turn writes nothing.
    fn report_gate(&self, report: super::gate_report::GateReport) {
        if report.decisions.is_empty() {
            return;
        }
        let Some(reporter) = self.shared.gate_report.lock().unwrap_or_else(|e| e.into_inner()).clone() else { return };
        std::thread::spawn(move || reporter.report(&report));
    }

    /// Hands reported counts to the writer, off the session lock. A missing model is recorded as `unspecified`, which has no rate.
    fn report_usage(&self, session: &str, generation: u64, usage: &super::usage::TurnUsage) {
        let report = {
            let inner = self.inner();
            let Some(live) = inner.live.get(session) else { return };
            if live.generation != generation || matches!(live.state, SessionState::Ended) {
                return;
            }
            UsageReport {
                provider: live.backend_name.clone(),
                model: usage.model.clone().or_else(|| live.model.clone()).unwrap_or_else(|| "unspecified".to_string()),
                session_id: session.to_string(),
                cwd: live.cwd.clone(),
                project_id: None,
                usage: usage.clone(),
            }
        };
        let Some(reporter) = self.shared.usage.lock().unwrap_or_else(|e| e.into_inner()).clone() else { return };
        std::thread::spawn(move || reporter.report(&report));
    }
}

impl Drop for Shared {
    fn drop(&mut self) {
        let inner = self.inner.get_mut().unwrap_or_else(|e| e.into_inner());
        let names: Vec<String> = inner.live.keys().cloned().collect();
        let mut backends: Vec<Backend> = names.iter().filter_map(|n| inner.take_backend(n)).collect();
        backends.append(&mut inner.pending_stops);
        for backend in backends {
            backend.stop();
        }
    }
}

#[cfg(test)]
mod field_tests {
    use super::*;

    #[test]
    fn real_names_pass_and_invisible_marks_are_refused() {
        let valid = [
            "C:/Users/danni/builds/dream-cmd",
            "José-María",
            "claude",
            "grok-code-1",
            "ភាសាខ្មែរ\u{17B4}",
            "ᠮᠣᠩᠭᠣᠯ\u{180B}",
        ];
        for name in valid {
            assert!(valid_field(name), "expected valid field: {name:?}");
        }
        let invalid = [
            "bad\u{200B}name",
            "bad\u{00AD}name",
            "bad\u{202E}name",
            "bad\u{2066}name",
            "bad\u{FEFF}name",
        ];
        for name in invalid {
            assert!(!valid_field(name), "expected invalid field: {name:?}");
        }
    }
}
