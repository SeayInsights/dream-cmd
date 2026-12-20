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

use std::sync::Arc;

use super::protocol::AlwaysScope;

/// What the gate is asked about: one approval a backend put to the owner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApprovalRequest {
    pub session_id: String,
    /// The folder the session runs in.
    pub cwd: String,
    pub request_id: String,
    pub tool: String,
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
    /// Gives the gate the record of which agent the owner has let use which connection (ADR 0023 decision 11), once the
    /// connections are open. A gate that holds no such record ignores it (the default).
    fn attach_connection_use(&self, _connection_use: Arc<dyn ConnectionUse>) {}
}

/// Which agent the owner has let use which connection. The session says who is asking; the record works out which agent that is.
/// Anything that cannot be told is an error, and the gate reads an error as "not yet": a call is asked, never allowed, for want of it.
pub trait ConnectionUse: Send + Sync {
    /// Whether the agent behind this session was let use the connection, by its name.
    fn approved(&self, session_id: &str, connection: &str) -> Result<bool, String>;
    /// Keeps that the agent behind this session was let use the connection.
    fn approve(&self, session_id: &str, connection: &str) -> Result<(), String>;
}
