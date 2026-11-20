//! The session supervisor (ADR 0005): sessions, their backends, and the one rule that everything that happens to a
//! session is in its log first.
//!
//! What it guarantees:
//! - **Log before delivery.** A message, an interrupt or an approval's answer is appended to the log before the backend
//!   is told. One that cannot be recorded is refused and never delivered, so the log never lacks something a backend acted on.
//! - **State comes from the log's rule.** A session's state is kept by applying `protocol::next_state` to each event as it
//!   is appended, and rebuilt by `protocol::replay` when the supervisor opens, so memory and log cannot disagree.
//! - **Nothing starts behind the owner's back.** A session that was open when the app closed is suspended on the next
//!   open, not restarted; `Resume` starts a new process for it, told that it continues the session.
//! - **A backend is trusted only as far as the rules.** An event the state cannot take (text from an idle agent) is a
//!   backend that has broken the rules: it is recorded as a failure, stopped, and the session suspended. What an old,
//!   replaced process still says is dropped.
//! - **One command at a time per session**, so the order the log holds is the order a backend is told; sessions do not
//!   wait on each other. Starting a backend holds up that session's other commands, not the others'.
//!
//! Not in this first version (ADR 0009 says to keep it small): a cap on warm sessions and suspending idle ones, a
//! backend's environment (each backend's own work order), and any transport but the loopback.

use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, TryLockError, Weak};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::Value;

use super::backend::{BackendEvent, BackendFactory, BackendSink, SessionBackend, StartSpec};
use super::event_log::{EventLog, LogError};
use super::protocol::{check_version, next_state, replay, Command, Event, EventKind, Outcome, RejectCode, ReplayError, Request, Response, SessionState, SessionSummary, PROTOCOL_VERSION};

/// The most text one message may carry. The log keeps whole events, and a backend reads a turn in one go.
pub const MAX_MESSAGE_BYTES: usize = 4 * 1024 * 1024;
const MAX_ID_BYTES: usize = 128;

pub type Clock = Arc<dyn Fn() -> u64 + Send + Sync>;

/// Milliseconds since 1970 by the system clock.
pub fn system_clock() -> Clock {
    Arc::new(|| SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0))
}

type Backend = Arc<Mutex<Box<dyn SessionBackend>>>;

struct Live {
    backend_name: String,
    cwd: String,
    state: SessionState,
    last_seq: u64,
    /// Which start of this session's backend is the current one. An event from any other start is dropped.
    generation: u64,
    backend: Option<Backend>,
    pending_request: Option<String>,
}

struct Inner {
    log: EventLog,
    live: HashMap<String, Live>,
    /// Sessions in the order they began.
    order: Vec<String>,
    damaged: Vec<(String, String)>,
    subs: Vec<Sender<Event>>,
    clock: Clock,
}

struct Shared {
    inner: Mutex<Inner>,
    session_locks: Mutex<HashMap<String, Arc<Mutex<()>>>>,
    factory: Arc<dyn BackendFactory>,
}

#[derive(Clone)]
pub struct Supervisor {
    shared: Arc<Shared>,
}

enum Rec {
    NotAllowed(String),
    Exists,
    Log(LogError),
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

fn valid_session_id(id: &str) -> bool {
    id.len() <= MAX_ID_BYTES
        && id.chars().next().is_some_and(|c| c.is_ascii_alphanumeric())
        && id.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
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

/// Ends a backend without ever waiting for it: if a call is in flight on it, the stop is made when that call returns.
fn stop_backend(backend: &Backend) {
    match backend.try_lock() {
        Ok(mut guard) => guard.stop(),
        Err(TryLockError::Poisoned(p)) => p.into_inner().stop(),
        Err(TryLockError::WouldBlock) => {
            let backend = backend.clone();
            std::thread::spawn(move || backend.lock().unwrap_or_else(|e| e.into_inner()).stop());
        }
    }
}

impl Inner {
    fn publish(&mut self, event: &Event) {
        self.subs.retain(|tx| tx.send(event.clone()).is_ok());
    }

    /// Appends `kind` to the session's log if the state allows it, and moves the state. The one place either happens.
    fn record(&mut self, session: &str, kind: EventKind) -> Result<Event, Rec> {
        let live = self.live.get_mut(session).ok_or_else(|| Rec::NotAllowed("no such session".to_string()))?;
        let after = next_state(Some(live.state), &kind)
            .ok_or_else(|| Rec::NotAllowed(format!("{} is not possible while the session is {}", kind_word(&kind), state_word(live.state))))?;
        let at = (self.clock)();
        let event = self.log.append(session, at, &kind).map_err(Rec::Log)?;
        live.state = after;
        live.last_seq = event.seq;
        match &kind {
            EventKind::ApprovalRequested { request_id, .. } => live.pending_request = Some(request_id.clone()),
            EventKind::ApprovalAnswered { .. } | EventKind::TurnEnded { .. } | EventKind::Suspended { .. } | EventKind::BackendFailed { .. } | EventKind::SessionEnded { .. } | EventKind::Resumed {} => {
                live.pending_request = None
            }
            _ => {}
        }
        self.publish(&event);
        Ok(event)
    }

    fn record_start(&mut self, session: &str, backend: &str, cwd: &str) -> Result<Event, Rec> {
        if self.live.contains_key(session) || self.damaged.iter().any(|d| d.0 == session) {
            return Err(Rec::Exists);
        }
        if !self.log.read(session, 0).map_err(Rec::Log)?.is_empty() {
            return Err(Rec::Exists);
        }
        let kind = EventKind::SessionStarted { backend: backend.to_string(), cwd: cwd.to_string() };
        let state = next_state(None, &kind).expect("a start can begin a session");
        let at = (self.clock)();
        let event = self.log.append(session, at, &kind).map_err(Rec::Log)?;
        self.live.insert(
            session.to_string(),
            Live { backend_name: backend.to_string(), cwd: cwd.to_string(), state, last_seq: event.seq, generation: 0, backend: None, pending_request: None },
        );
        self.order.push(session.to_string());
        self.publish(&event);
        Ok(event)
    }

    /// Takes the backend away from the session, so nothing more is delivered to it and what it still says is dropped.
    fn take_backend(&mut self, session: &str) -> Option<Backend> {
        let live = self.live.get_mut(session)?;
        live.generation += 1;
        live.backend.take()
    }

    /// A session the log can no longer be trusted for: it is set aside and every command to it is refused until the
    /// supervisor is opened again and reads the log afresh.
    fn mark_damaged(&mut self, session: &str, why: String) {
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
    })
}

fn session_of(c: &Command) -> Option<&str> {
    match c {
        Command::StartSession { session_id, .. }
        | Command::SendMessage { session_id, .. }
        | Command::Interrupt { session_id }
        | Command::AnswerApproval { session_id, .. }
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
        let log = EventLog::open(path)?;
        let mut inner = Inner { log, live: HashMap::new(), order: Vec::new(), damaged: Vec::new(), subs: Vec::new(), clock };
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
                    let (backend_name, cwd) = match &events[0].kind {
                        EventKind::SessionStarted { backend, cwd } => (backend.clone(), cwd.clone()),
                        _ => unreachable!("replay accepts a log only if it begins with a start"),
                    };
                    inner.live.insert(
                        session.clone(),
                        Live { backend_name, cwd, state, last_seq: events.len() as u64, generation: 0, backend: None, pending_request: None },
                    );
                    inner.order.push(session);
                }
                Err(e) => inner.damaged.push((session, describe(&e))),
            }
        }
        let open: Vec<String> = inner.order.iter().filter(|s| matches!(inner.live[*s].state, SessionState::Idle | SessionState::Running | SessionState::WaitingApproval)).cloned().collect();
        for session in open {
            if let Err(Rec::Log(e)) = inner.record(&session, EventKind::Suspended { reason: "the app was closed or restarted".to_string() }) {
                inner.mark_damaged(&session, e.to_string());
            }
        }
        Ok(Supervisor { shared: Arc::new(Shared { inner: Mutex::new(inner), session_locks: Mutex::new(HashMap::new()), factory }) })
    }

    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.shared.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Every event the supervisor appends from now on, as it is appended, from commands and from backends alike. A
    /// reply to a command also carries the events that command appended, so a consumer tells them apart by
    /// `(session_id, seq)`.
    pub fn subscribe(&self) -> Receiver<Event> {
        let (tx, rx) = channel();
        self.inner().subs.push(tx);
        rx
    }

    /// Sessions whose log breaks the rules or has a number missing, with why. They are not listed and take no commands.
    pub fn damaged(&self) -> Vec<(String, String)> {
        self.inner().damaged.clone()
    }

    /// Ends every backend. The log keeps the sessions; the next open suspends them.
    pub fn shutdown(&self) {
        let backends: Vec<Backend> = {
            let mut inner = self.inner();
            let names: Vec<String> = inner.live.keys().cloned().collect();
            names.iter().filter_map(|n| inner.take_backend(n)).collect()
        };
        for b in backends {
            stop_backend(&b);
        }
    }

    fn session_lock(&self, session: &str) -> Arc<Mutex<()>> {
        self.shared.session_locks.lock().unwrap_or_else(|e| e.into_inner()).entry(session.to_string()).or_default().clone()
    }

    /// One request as text, one response as text: the boundary every transport uses.
    pub fn handle_json(&self, text: &str) -> String {
        let reject = |id: u64, code: RejectCode, message: String| {
            serde_json::to_string(&Response { v: PROTOCOL_VERSION, id, outcome: rej(code, message) }).expect("a response is always JSON")
        };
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
                return rej(RejectCode::MalformedRequest, "a session name is 1 to 128 letters, digits, dots, dashes or underscores, and begins with a letter or digit");
            }
        }
        match command {
            Command::ListSessions {} => self.list(),
            Command::Replay { session_id, after_seq } => self.replay(&session_id, after_seq),
            other => {
                let lock = self.session_lock(session_of(&other).expect("every other command names a session"));
                let _one_at_a_time = lock.lock().unwrap_or_else(|e| e.into_inner());
                self.execute_locked(other)
            }
        }
    }

    fn list(&self) -> Outcome {
        let inner = self.inner();
        let sessions = inner
            .order
            .iter()
            .filter_map(|s| inner.live.get(s).map(|l| SessionSummary { session_id: s.clone(), backend: l.backend_name.clone(), cwd: l.cwd.clone(), state: l.state, last_seq: l.last_seq }))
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

    fn execute_locked(&self, command: Command) -> Outcome {
        match command {
            Command::StartSession { session_id, backend, cwd } => self.start_session(session_id, backend, cwd),
            Command::SendMessage { session_id, from, text } => self.send_message(&session_id, from, text),
            Command::Interrupt { session_id } => self.interrupt(&session_id),
            Command::AnswerApproval { session_id, request_id, allow } => self.answer_approval(&session_id, &request_id, allow),
            Command::Suspend { session_id } => self.suspend(&session_id),
            Command::Resume { session_id } => self.resume(&session_id),
            Command::End { session_id } => self.end(&session_id),
            Command::Replay { .. } | Command::ListSessions {} => unreachable!("answered before the session's lock"),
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

    /// Starts a backend for the session. The lock on the supervisor is not held while the process starts.
    fn launch(&self, session: &str, resume: bool) -> Result<(), String> {
        let (generation, spec) = {
            let mut inner = self.inner();
            let live = inner.live.get_mut(session).ok_or_else(|| "no such session".to_string())?;
            live.generation += 1;
            (live.generation, StartSpec { session_id: session.to_string(), backend: live.backend_name.clone(), cwd: live.cwd.clone(), resume })
        };
        let sink = self.sink_for(session, generation);
        let backend: Backend = Arc::new(Mutex::new(self.shared.factory.start(&spec, sink)?));
        let mut inner = self.inner();
        match inner.live.get_mut(session) {
            Some(live) if live.generation == generation && live.state != SessionState::Ended => {
                live.backend = Some(backend);
                Ok(())
            }
            _ => {
                drop(inner);
                stop_backend(&backend);
                Err("the session ended or its backend failed while the backend was starting".to_string())
            }
        }
    }

    /// The backend could not be started or told something: record why, stop it, and say so.
    fn backend_error(&self, session: &str, reason: String) -> Outcome {
        let taken = {
            let mut inner = self.inner();
            let _ = inner.record(session, EventKind::BackendFailed { reason: reason.clone() });
            inner.take_backend(session)
        };
        if let Some(b) = taken {
            stop_backend(&b);
        }
        rej(RejectCode::BackendUnavailable, reason)
    }

    fn start_session(&self, session_id: String, backend: String, cwd: String) -> Outcome {
        if backend.is_empty() || cwd.is_empty() {
            return rej(RejectCode::MalformedRequest, "a session needs a backend and a folder");
        }
        let event = match record_outcome(self.inner().record_start(&session_id, &backend, &cwd)) {
            Ok(e) => e,
            Err(o) => return o,
        };
        match self.launch(&session_id, false) {
            Ok(()) => Outcome::Ok { events: vec![event] },
            Err(reason) => self.backend_error(&session_id, reason),
        }
    }

    fn send_message(&self, session: &str, from: String, text: String) -> Outcome {
        if from.is_empty() || text.is_empty() {
            return rej(RejectCode::MalformedRequest, "a message needs a sender and some text");
        }
        if text.len() > MAX_MESSAGE_BYTES {
            return rej(RejectCode::MalformedRequest, format!("a message is at most {MAX_MESSAGE_BYTES} bytes"));
        }
        let kind = EventKind::MessageSent { from, text: text.clone() };
        let (event, backend) = {
            let mut inner = self.inner();
            if let Some(refusal) = inner.gate(session, &kind) {
                return refusal;
            }
            let Some(backend) = inner.live[session].backend.clone() else {
                return rej(RejectCode::BackendUnavailable, "the session's backend is not running");
            };
            match record_outcome(inner.record(session, kind)) {
                Ok(e) => (e, backend),
                Err(o) => return o,
            }
        };
        let delivered = backend.lock().unwrap_or_else(|e| e.into_inner()).send(&text);
        match delivered {
            Ok(()) => Outcome::Ok { events: vec![event] },
            Err(reason) => self.backend_error(session, reason),
        }
    }

    fn interrupt(&self, session: &str) -> Outcome {
        let (event, backend) = {
            let mut inner = self.inner();
            if let Some(refusal) = inner.gate(session, &EventKind::Interrupted {}) {
                return refusal;
            }
            let Some(backend) = inner.live[session].backend.clone() else {
                return rej(RejectCode::BackendUnavailable, "the session's backend is not running");
            };
            match record_outcome(inner.record(session, EventKind::Interrupted {})) {
                Ok(e) => (e, backend),
                Err(o) => return o,
            }
        };
        let told = backend.lock().unwrap_or_else(|e| e.into_inner()).interrupt();
        match told {
            Ok(()) => Outcome::Ok { events: vec![event] },
            Err(reason) => self.backend_error(session, reason),
        }
    }

    fn answer_approval(&self, session: &str, request_id: &str, allow: bool) -> Outcome {
        let kind = EventKind::ApprovalAnswered { request_id: request_id.to_string(), allow };
        let (event, backend) = {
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
            match record_outcome(inner.record(session, kind)) {
                Ok(e) => (e, backend),
                Err(o) => return o,
            }
        };
        let told = backend.lock().unwrap_or_else(|e| e.into_inner()).answer_approval(request_id, allow);
        match told {
            Ok(()) => Outcome::Ok { events: vec![event] },
            Err(reason) => self.backend_error(session, reason),
        }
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
            stop_backend(&b);
        }
        Outcome::Ok { events: vec![event] }
    }

    fn resume(&self, session: &str) -> Outcome {
        let event = {
            let mut inner = self.inner();
            if let Some(refusal) = inner.gate(session, &EventKind::Resumed {}) {
                return refusal;
            }
            match record_outcome(inner.record(session, EventKind::Resumed {})) {
                Ok(e) => e,
                Err(o) => return o,
            }
        };
        match self.launch(session, true) {
            Ok(()) => Outcome::Ok { events: vec![event] },
            Err(reason) => self.backend_error(session, reason),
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
            stop_backend(&b);
        }
        Outcome::Ok { events: vec![event] }
    }

    /// What a backend reports, on whatever thread it reports it.
    fn on_backend_event(&self, session: &str, generation: u64, event: BackendEvent) {
        let to_stop = {
            let mut inner = self.inner();
            let current = match inner.live.get(session) {
                Some(live) if live.generation == generation && live.state != SessionState::Ended => live.state,
                _ => return, // an old process, or a session that is over
            };
            let (kind, ends_backend) = match event {
                BackendEvent::Text(text) => (EventKind::AgentText { text }, false),
                BackendEvent::TurnEnded { ok, reason } => (EventKind::TurnEnded { ok, reason }, false),
                BackendEvent::ApprovalRequested { request_id, tool } => (EventKind::ApprovalRequested { request_id, tool }, false),
                BackendEvent::Failed(reason) => (EventKind::BackendFailed { reason }, true),
            };
            match inner.record(session, kind.clone()) {
                Ok(_) if ends_backend => inner.take_backend(session),
                Ok(_) | Err(Rec::Exists) => None,
                Err(Rec::NotAllowed(_)) => {
                    let reason = format!("unexpected {} from the backend while the session was {}", kind_word(&kind), state_word(current));
                    let _ = inner.record(session, EventKind::BackendFailed { reason });
                    inner.take_backend(session)
                }
                Err(Rec::Log(e)) => {
                    // what the backend did cannot be recorded, so the session is set aside rather than carried on without a record
                    let taken = inner.take_backend(session);
                    inner.mark_damaged(session, format!("the log could not be written: {e}"));
                    taken
                }
            }
        };
        if let Some(b) = to_stop {
            stop_backend(&b);
        }
    }
}

impl Drop for Shared {
    fn drop(&mut self) {
        let inner = self.inner.get_mut().unwrap_or_else(|e| e.into_inner());
        let names: Vec<String> = inner.live.keys().cloned().collect();
        for backend in names.iter().filter_map(|n| inner.take_backend(n)) {
            stop_backend(&backend);
        }
    }
}
