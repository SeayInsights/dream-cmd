//! The interface a session's backend implements (ADR 0009): Claude over stream-json, Codex over its app server, and
//! later ACP. The supervisor knows a backend only through this, so it is identical for every agent, and the approval
//! gate (ADR 0007) can sit above it.
//!
//! The supervisor builds the environment a backend gets; a backend must not pass its own parent's through
//! (ADR 0016: a child CLI must not inherit the parent's `CLAUDE*` variables). That is the backend's work order, not this one.

use std::sync::Arc;

/// What a backend is started with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartSpec {
    pub session_id: String,
    pub backend: String,
    pub cwd: String,
    /// True when the session already has a history and the new process continues it, by the session's id.
    pub resume: bool,
}

/// What a backend reports, from any thread, as it happens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackendEvent {
    Text(String),
    /// The backend's own word that the turn is over. The supervisor does not guess it.
    TurnEnded { ok: bool, reason: Option<String> },
    ApprovalRequested { request_id: String, tool: String },
    /// The process ended or broke without being asked to.
    Failed(String),
}

/// Where a backend sends its events. It belongs to one start of one session: once that process has been replaced or
/// stopped, what it is given is dropped. It may be called from any thread, including from inside `send`.
pub type BackendSink = Arc<dyn Fn(BackendEvent) + Send + Sync + 'static>;

pub trait SessionBackend: Send {
    /// Hand over a user turn. An error means the backend could not take it.
    fn send(&mut self, text: &str) -> Result<(), String>;
    fn answer_approval(&mut self, request_id: &str, allow: bool) -> Result<(), String>;
    fn interrupt(&mut self) -> Result<(), String>;
    /// End the process and what it started. Safe to call twice. It must not wait for a `send` that is stuck: a backend
    /// keeps its own way to kill the process.
    fn stop(&mut self);
}

pub trait BackendFactory: Send + Sync {
    /// Start a process for a session. An error is why it could not.
    fn start(&self, spec: &StartSpec, sink: BackendSink) -> Result<Box<dyn SessionBackend>, String>;
}
