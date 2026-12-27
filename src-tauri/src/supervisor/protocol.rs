//! The supervisor's message contract (ADR 0005): commands go in, events come out, both as JSON with a version.
//!
//! These are plain serde types and nothing else, so the same messages can cross a loopback test transport today
//! and a process boundary later. A field this version does not name is refused, not ignored: a peer on a newer
//! contract must not be half understood. `replay` is the one rule that says what state a session is in; the
//! supervisor and anything that reads the log use it, so the state is never kept anywhere it can disagree with the log.

use serde::{Deserialize, Serialize};

/// The version every request, response and event carries. A message with another version is refused.
pub const PROTOCOL_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProtocolError {
    UnsupportedVersion { got: u32, supported: u32 },
}

pub fn check_version(got: u32) -> Result<(), ProtocolError> {
    if got == PROTOCOL_VERSION {
        Ok(())
    } else {
        Err(ProtocolError::UnsupportedVersion { got, supported: PROTOCOL_VERSION })
    }
}

/// How far an "allow always" reaches: this session, the sessions in this session's folder, or every session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AlwaysScope {
    Session,
    Project,
    User,
}

/// What the owner or the interface asks of the supervisor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    /// Begin a session on a backend, in a folder. The caller names the session, so a retry of a lost reply cannot start two.
    /// `agent_id` says which stored agent (ADR 0021) the session is, and `model` the model it runs on; each is left out for a
    /// session that is neither (the backend's own default model). Both are in the log and are what a resume starts again on.
    StartSession {
        session_id: String,
        backend: String,
        cwd: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        agent_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model: Option<String>,
    },
    /// A user turn. `from` says who wrote it (the owner, or another agent), and the log keeps it.
    SendMessage { session_id: String, from: String, text: String },
    Interrupt { session_id: String },
    /// The answer to the approval a session is waiting on. Who may give it is the approval gate's rule (ADR 0007), not this contract's.
    AnswerApproval { session_id: String, request_id: String, allow: bool },
    /// Allow the approval the session is waiting on, and every later request for the same tool in `scope` (ADR 0007: "allow
    /// always" carries an explicit scope). The gate records the rule before the answer is delivered; one it cannot record or
    /// keep is refused and the approval keeps waiting.
    AllowAlways { session_id: String, request_id: String, scope: AlwaysScope },
    /// Stop the backend process but keep the session; only an idle session is suspended this way.
    Suspend { session_id: String },
    /// Start a backend again for a suspended session, by its id.
    Resume { session_id: String },
    End { session_id: String },
    /// The session's events after `after_seq`, from the log.
    Replay { session_id: String, after_seq: u64 },
    ListSessions {},
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub v: u32,
    /// The caller's number for this request; the response carries it back.
    pub id: u64,
    pub command: Command,
}

/// One fact about a session, appended to its log in order. State is what folding these gives.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum EventKind {
    SessionStarted {
        backend: String,
        cwd: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        agent_id: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model: Option<String>,
    },
    MessageSent { from: String, text: String },
    AgentText { text: String },
    /// The backend says the turn is over. A supervisor never decides that for it (ADR 0016: hooks can run after the reply).
    TurnEnded { ok: bool, reason: Option<String> },
    /// The project's own check command finished after the turn. `exit_code` is absent when the command did not finish.
    /// The model does not supply this result.
    CheckRan { exit_code: Option<i32>, timed_out: bool },
    ApprovalRequested {
        request_id: String,
        tool: String,
        /// Optional concise preview of the tool arguments (sanitized and redacted).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        detail: Option<String>,
    },
    /// The backend called a tool. The owner sees it; nothing is decided by it. A call the owner was asked about has its own
    /// `approval_requested` as well.
    ToolUsed {
        tool: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        summary: Option<String>,
        /// The file it changed, for a tool that edits a file.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        file: Option<String>,
    },
    ApprovalAnswered { request_id: String, allow: bool },
    /// The approval gate answered the request by its rules (ADR 0007), so that no one was asked. `by` says what decided it, in
    /// words. `audit_unavailable` is true when the answer is a refusal because the decision could not be recorded in the audit
    /// log, or when a deny could not be recorded: a state to show as "audit log unavailable", not as a rule's deny.
    ApprovalDecided { request_id: String, allow: bool, by: String, audit_unavailable: bool },
    /// The backend says the request it put to the owner is withdrawn: the CLI took it back and nobody waits for an answer. The
    /// session runs again; an answer that comes after is refused, and one that was recorded just before is failed (ADR 0018).
    ApprovalWithdrawn { request_id: String },
    Interrupted {},
    Suspended { reason: String },
    Resumed {},
    /// The backend process ended or broke without being asked to. The session stays and can be resumed.
    BackendFailed { reason: String },
    SessionEnded { reason: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    pub v: u32,
    pub session_id: String,
    /// 1, 2, 3 ... per session, with no gaps.
    pub seq: u64,
    pub at_ms: u64,
    pub kind: EventKind,
}

/// A session's presence (ADR 0010): what the interface shows, taken from the log and never invented.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionState {
    Idle,
    Running,
    WaitingApproval,
    Suspended,
    Ended,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionSummary {
    pub session_id: String,
    pub backend: String,
    pub cwd: String,
    pub state: SessionState,
    pub last_seq: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RejectCode {
    UnsupportedVersion,
    MalformedRequest,
    UnknownSession,
    SessionExists,
    WrongState,
    BackendUnavailable,
    LogUnavailable,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
pub enum Outcome {
    /// Done. The events are the ones this request appended to the log, or, for a replay, the ones asked for.
    Ok { events: Vec<Event> },
    Sessions { sessions: Vec<SessionSummary> },
    Rejected { code: RejectCode, message: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Response {
    pub v: u32,
    pub id: u64,
    pub outcome: Outcome,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReplayError {
    Empty,
    /// The numbers must run 1, 2, 3 ... without a skip or a repeat.
    Gap { expected: u64, found: u64 },
    /// An event that cannot follow the state the earlier events left. `state` is that state, `None` before the start.
    OutOfOrder { seq: u64, state: Option<SessionState>, event: String },
    MixedSessions { first: String, found: String },
}

/// The state after `kind`, or `None` when `kind` cannot follow `state`. `None` before the session started.
/// The supervisor asks this before it appends, and `replay` asks it of every event, so both hold one rule.
pub fn next_state(state: Option<SessionState>, kind: &EventKind) -> Option<SessionState> {
    use SessionState::*;
    let Some(state) = state else {
        return matches!(kind, EventKind::SessionStarted { .. }).then_some(Idle);
    };
    if state == Ended {
        return None;
    }
    match (kind, state) {
        (EventKind::SessionStarted { .. }, _) => None,
        // Only an idle session takes a message. The CLI runs a message sent during a turn as a turn of its own after this
        // one (ADR 0018), and one `turn_ended` would then make the session look idle while the second turn is still said.
        (EventKind::MessageSent { .. }, Idle) => Some(Running),
        // Words that follow a request for an approval mean the CLI withdrew the request and went on (ADR 0018): it is moot,
        // and the session is running again. (The CLI was seen to withdraw only to end the turn, which `turn_ended` covers.)
        (EventKind::AgentText { .. }, Running | WaitingApproval) => Some(Running),
        // An interrupt of a turn that waits for an approval ends the turn: the CLI withdraws the request and prints an
        // aborted `result` (ADR 0018), and the approval that waited is then moot.
        (EventKind::ToolUsed { .. }, Running | WaitingApproval) => Some(state),
        (EventKind::TurnEnded { .. }, Running | WaitingApproval) => Some(Idle),
        (EventKind::CheckRan { .. }, Idle) => Some(Idle),
        (EventKind::ApprovalRequested { .. }, Running) => Some(WaitingApproval),
        (EventKind::ApprovalAnswered { .. }, WaitingApproval) => Some(Running),
        (EventKind::ApprovalDecided { .. }, WaitingApproval) => Some(Running),
        (EventKind::ApprovalWithdrawn { .. }, WaitingApproval) => Some(Running),
        (EventKind::Interrupted {}, Running | WaitingApproval) => Some(state),
        (EventKind::Suspended { .. }, Idle | Running | WaitingApproval) => Some(Suspended),
        (EventKind::Resumed {}, Suspended) => Some(Idle),
        (EventKind::BackendFailed { .. }, Idle | Running | WaitingApproval) => Some(Suspended),
        (EventKind::SessionEnded { .. }, _) => Some(Ended),
        _ => None,
    }
}

/// Folds one session's events, oldest first, into the state they leave it in. It refuses a log that is empty, that
/// mixes sessions, that skips or repeats a number, or that holds an event that cannot follow the state before it.
pub fn replay(events: &[Event]) -> Result<SessionState, ReplayError> {
    let first = events.first().ok_or(ReplayError::Empty)?;
    let mut state: Option<SessionState> = None;
    for (index, event) in events.iter().enumerate() {
        if event.session_id != first.session_id {
            return Err(ReplayError::MixedSessions { first: first.session_id.clone(), found: event.session_id.clone() });
        }
        let expected = index as u64 + 1;
        if event.seq != expected {
            return Err(ReplayError::Gap { expected, found: event.seq });
        }
        match next_state(state, &event.kind) {
            Some(after) => state = Some(after),
            None => return Err(ReplayError::OutOfOrder { seq: event.seq, state, event: format!("{:?}", event.kind) }),
        }
    }
    Ok(state.expect("a non-empty log that replayed has a state"))
}
