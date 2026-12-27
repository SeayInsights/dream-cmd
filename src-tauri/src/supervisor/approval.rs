//! The approval gate as the supervisor sees it (ADR 0007 and 0019). The supervisor asks the gate about every approval a
//! backend puts to the owner and does what the gate says; the rules, the profiles and the audit log are the gate's.
//!
//! What the supervisor guarantees around it:
//! - A request a gate answers is answered **after** the gate has written its audit record, and the supervisor's own log
//!   records the answer before the backend is told (ADR 0017).
//! - A request that the gate could not record (`audit_unavailable`) is answered Deny and says so in the event, as data.
//! - An owner's answer is recorded in the audit log by the gate before it is delivered; an Allow that cannot be recorded is
//!   refused, and a Deny is delivered whether or not it can be recorded (a refusal never fails open).
//! - An agent never approves its own action: the backend's events are what the gate is asked about, and nothing a backend says
//!   is an answer.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::protocol::AlwaysScope;

/// What the gate is asked about: one approval a backend put to the owner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApprovalRequest {
    pub session_id: String,
    /// The folder the session runs in.
    pub cwd: String,
    pub request_id: String,
    pub tool: String,
    /// The command, path, or address the backend showed. It is not written to the audit log. None when there was nothing to show.
    pub argument: Option<String>,
}

impl ApprovalRequest {
    pub fn named(session_id: impl Into<String>, cwd: impl Into<String>, request_id: impl Into<String>, tool: impl Into<String>) -> Self {
        Self { session_id: session_id.into(), cwd: cwd.into(), request_id: request_id.into(), tool: tool.into(), argument: None }
    }
}

/// A decision looked up without writing an audit record. A gate that does not preview says Ask.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preview {
    Allow,
    Ask,
    Deny,
}

/// What the gate says to do with a request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GateOutcome {
    /// Answer it now. `by` says who or what decided, in words ("profile reviewer sets edit_files"). `audit_unavailable` is the
    /// reason the decision could not be recorded, when that is why it is a refusal or when a deny could not be logged.
    Answer { allow: bool, by: String, audit_unavailable: Option<String> },
    /// Leave it for the owner: the request waits, as it did before the gate.
    AskOwner,
}

/// What the gate says when the owner's allow arrives for a request that has been waiting (ADR 0019, decision 11).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Recheck {
    /// The request is not denied now: the owner's allow may be delivered.
    Allowed,
    /// The rules now deny it. `why` says what decides, in words. The gate has recorded the refusal if it could.
    Denied { why: String },
}

pub trait ApprovalGate: Send + Sync {
    /// Decides and records a request. May do disk work: the supervisor calls it off the backend's thread.
    fn on_request(&self, request: &ApprovalRequest) -> GateOutcome;
    /// Records the owner's answer before it is delivered. An error is why it could not be recorded.
    fn record_owner_answer(&self, request: &ApprovalRequest, allow: bool) -> Result<(), String>;
    /// Records and keeps the owner's "allow always" for the request's tool, in the scope the owner chose. An error is why
    /// nothing was kept.
    fn allow_always(&self, request: &ApprovalRequest, scope: AlwaysScope) -> Result<(), String>;
    /// Decides the request again, from the rules as they are now, when the owner's allow arrives. A gate that has no rules to
    /// ask again says `Allowed` (the default), which leaves the owner's word as it is.
    fn recheck(&self, _request: &ApprovalRequest) -> Recheck {
        Recheck::Allowed
    }
    /// Why the gate decides this request as it does, in the gate's own words (never the argument). A gate that cannot say returns None.
    fn explain(&self, _request: &ApprovalRequest) -> Option<String> {
        None
    }
    /// What the Gate page shows: the rules as they are now and whether the gate can be trusted to record. None when there is no such gate.
    fn overview(&self) -> Option<serde_json::Value> {
        None
    }
    /// Takes an ALLOW rule away, recorded first. A deny or ask rule is refused: removing one would loosen the gate.
    fn remove_allow_rule(&self, _id: &str) -> Result<(), String> {
        Err("there is no approval gate".to_string())
    }
    /// Gives the gate the record of which agent the owner has let use which connection (ADR 0023 decision 11), once the
    /// connections are open. A gate that holds no such record ignores it (the default).
    fn attach_connection_use(&self, _connection_use: Arc<dyn ConnectionUse>) {}
    /// The grants this gate issues for the calls it let through to a connection's tool (ADR 0023 decision 11): the gateway runs a
    /// connection's tool only against one. A gate that issues none (the default) lets no connection tool run.
    fn call_grants(&self) -> Option<Arc<CallGrants>> {
        None
    }
    /// The profile this session uses instead of the one in the rules file. `None` clears it.
    /// A gate with one profile for every session ignores it (the default).
    fn bind_session_profile(&self, _session_id: &str, _profile: Option<&str>) {}
    /// Per-tool `allow` / `ask` / `deny` overrides bound to one session.
    fn bind_session_tool_rules(&self, _session_id: &str, _rules: &std::collections::BTreeMap<String, String>) {}
    /// Whether this session's profile allows file edits. False when this gate has one profile for every session.
    fn allows_file_edits(&self, _session_id: &str) -> bool {
        false
    }
    /// The profile word bound to this session, when the gate has one.
    fn profile_word(&self, _session_id: &str) -> Option<String> {
        None
    }
    /// The decision a request would get now, without an audit record. Ask when this gate does not preview,
    /// so a caller does not treat silence as Allow.
    fn preview(&self, _request: &ApprovalRequest) -> Preview {
        Preview::Ask
    }
}

/// How long a grant is good for: the CLI calls the tool as soon as the gate has answered, so this is for a slow machine, not a wait.
pub const GRANT_LIFETIME: Duration = Duration::from_secs(60);
/// The most grants held at once; the oldest goes first. A session that is allowed and never calls cannot fill the memory.
const MOST_GRANTS: usize = 256;

/// The gate's record of the calls to a connection's tool that it let through (ADR 0023 decision 11): one grant per allowed call, for a
/// session and the tool as the gateway names it (`<connection>__<tool>`), used up by the call it was issued for. The agent's token
/// says who is calling and nothing more: a call that the gate did not decide has no grant, so a process that holds the token has none.
pub struct CallGrants {
    held: Mutex<VecDeque<(String, String, Duration)>>,
    lifetime: Duration,
    clock: Box<dyn Fn() -> Duration + Send + Sync>,
}

impl Default for CallGrants {
    fn default() -> CallGrants {
        let start = Instant::now();
        CallGrants::with_clock(GRANT_LIFETIME, Box::new(move || start.elapsed()))
    }
}

impl std::fmt::Debug for CallGrants {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "CallGrants({} held)", self.held.lock().unwrap_or_else(|e| e.into_inner()).len())
    }
}

impl CallGrants {
    pub fn new() -> CallGrants {
        CallGrants::default()
    }

    /// Grants that last `lifetime` by `clock` (the time since some start): a test gives its own.
    pub fn with_clock(lifetime: Duration, clock: Box<dyn Fn() -> Duration + Send + Sync>) -> CallGrants {
        CallGrants { held: Mutex::new(VecDeque::new()), lifetime, clock }
    }

    /// The gate let this session's call to this tool through.
    pub fn issue(&self, session_id: &str, tool: &str) {
        let now = (self.clock)();
        let mut held = self.held.lock().unwrap_or_else(|e| e.into_inner());
        held.retain(|(_, _, at)| now.saturating_sub(*at) < self.lifetime);
        if held.len() >= MOST_GRANTS {
            held.pop_front();
        }
        held.push_back((session_id.to_string(), tool.to_string(), now));
    }

    /// Uses up one grant for this session and tool; false when there is none (never issued, used, or too old).
    pub fn take(&self, session_id: &str, tool: &str) -> bool {
        let now = (self.clock)();
        let mut held = self.held.lock().unwrap_or_else(|e| e.into_inner());
        held.retain(|(_, _, at)| now.saturating_sub(*at) < self.lifetime);
        match held.iter().position(|(s, t, _)| s == session_id && t == tool) {
            Some(i) => {
                held.remove(i);
                true
            }
            None => false,
        }
    }
}

/// Which agent the owner has let use which connection. The session says who is asking; the record works out which agent that is.
/// Anything that cannot be told is an error, and the gate reads an error as "not yet": a call is asked, never allowed, for want of it.
pub trait ConnectionUse: Send + Sync {
    /// Whether the agent behind this session was let use the connection, by its name.
    fn approved(&self, session_id: &str, connection: &str) -> Result<bool, String>;
    /// Keeps that the agent behind this session was let use the connection.
    fn approve(&self, session_id: &str, connection: &str) -> Result<(), String>;
}
