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
    /// True when a message was recorded for the session before: a conversation exists, or should, for a resume to continue.
    /// A session that was started and suspended without one has nothing to resume, and that is not an error.
    pub had_messages: bool,
    /// The stored agent this session is, when it is one (ADR 0021).
    pub agent_id: Option<String>,
    /// The model the session was started on, when one was named: a resume starts on the same one. `None` is the backend's own
    /// default.
    pub model: Option<String>,
}

/// A model is a name: it cannot be given in a form the CLI would read as an option.
pub fn valid_model(model: &str) -> bool {
    !model.is_empty()
        && model.len() <= 128
        && !model.starts_with('-')
        && model.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b':' | b'[' | b']' | b'/'))
}

/// Produces a concise, sanitized, secret-redacted preview of a tool's input JSON for operator approval prompts.
/// Returns `None` when the input carries no meaningful preview (null, empty string, or empty object/array).
pub fn summarize_tool_input(input: &serde_json::Value) -> Option<String> {
    use serde_json::Value;

    let raw = match input {
        Value::Null => return None,
        Value::String(s) => s.trim().to_string(),
        Value::Object(map) if map.is_empty() => return None,
        Value::Object(map) => {
            let nested_args = map.get("args").or_else(|| map.get("rawInput")).and_then(Value::as_object);
            let pick = |keys: &[&str]| -> Option<String> {
                for key in keys {
                    let val = map.get(*key).or_else(|| nested_args.and_then(|a| a.get(*key)));
                    match val {
                        Some(Value::String(s)) if !s.trim().is_empty() => return Some(s.trim().to_string()),
                        Some(Value::Array(items)) if !items.is_empty() => {
                            let joined: Vec<&str> = items.iter().filter_map(Value::as_str).collect();
                            if !joined.is_empty() {
                                return Some(joined.join(" "));
                            }
                        }
                        _ => {}
                    }
                }
                None
            };
            pick(&["command", "cmd", "CommandLine", "file_path", "path", "TargetFile", "AbsolutePath", "DirectoryPath", "url", "Url", "query", "Query", "pattern", "Pattern", "title"])
                .unwrap_or_else(|| serde_json::to_string(input).unwrap_or_default())
        }
        Value::Array(items) if items.is_empty() => return None,
        other => serde_json::to_string(other).unwrap_or_default(),
    };
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed == "{}" || trimmed == "[]" {
        return None;
    }
    let clean = crate::supervisor::claude::stream::plain(trimmed);
    let clipped = crate::supervisor::claude::stream::clip(&clean, crate::supervisor::claude::stream::MAX_REASON_BYTES);
    let clipped = clipped.trim().to_string();
    if clipped.is_empty() { None } else { Some(clipped) }
}

/// What a backend reports, from any thread, as it happens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackendEvent {
    Text(String),
    /// The backend's own word that the turn is over. The supervisor does not guess it.
    TurnEnded { ok: bool, reason: Option<String> },
    /// Counts the turn's payload reported. A turn that does not send this has no usage row.
    UsageReported(crate::supervisor::usage::TurnUsage),
    /// The backend called a tool, whether or not anyone was asked. Shown, never acted on.
    ToolUsed { tool: String, summary: Option<String>, file: Option<String> },
    ApprovalRequested { request_id: String, tool: String, detail: Option<String> },
    /// The backend's own word that a request it put to the owner is withdrawn (the CLI took it back). One that is not the
    /// request the log waits for any more (it was answered, or the turn ended) is dropped by the supervisor.
    ApprovalWithdrawn { request_id: String },
    /// The process ended or broke without being asked to.
    Failed(String),
}

/// Where a backend sends its events. It belongs to one start of one session: once that process has been replaced or
/// stopped, what it is given is dropped. It may be called from any thread, including from inside `send`.
pub type BackendSink = Arc<dyn Fn(BackendEvent) + Send + Sync + 'static>;

/// The current saved instructions of an agent, read when its backend starts or resumes.
pub type AgentInstructions = Arc<dyn Fn(&str) -> Result<Option<String>, String> + Send + Sync>;

/// A running backend. Every method takes `&self` and may be called from a different thread while another is still
/// running, `send` included: a backend that is stuck in `send` must still be stoppable and interruptible, because that
/// is the case the owner needs `end` and `interrupt` for. A backend synchronises itself and keeps its own way to kill
/// its process that does not wait for a call.
pub trait SessionBackend: Send + Sync {
    /// Hand over a user turn. An error means the backend could not take it. It may take a long time and may be stuck.
    fn send(&self, text: &str) -> Result<(), String>;
    fn answer_approval(&self, request_id: &str, allow: bool) -> Result<(), String>;
    fn interrupt(&self) -> Result<(), String>;
    /// End the process and what it started, at once and without waiting for any other call to return. Safe to call twice.
    fn stop(&self);
}

/// Something the approval gate cannot hold on a backend: a kind of action the backend does not put to the gate, so that no rule or
/// profile can refuse it (ADR 0011: where a backend cannot enforce a rule, the panel says so and does not show Deny for what it
/// cannot block). It says what, and why, in words an owner can read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GateLimit {
    pub what: &'static str,
    pub why: &'static str,
}

/// What a session's CLI is given to reach the tools Dream Command hosts for it (ADR 0022): an MCP configuration that holds a
/// placeholder for the token and never the token, the variables the token travels in, and what to do when the session's process
/// is stopped (the token is revoked).
pub struct ToolAccess {
    /// The JSON the CLI's `--mcp-config` takes.
    pub mcp_config: String,
    /// Variables added to the session's environment: the token.
    pub env: Vec<(String, String)>,
    /// Called once when the process is stopped.
    pub release: Box<dyn Fn() + Send + Sync>,
    /// The CLI is started with `--strict-mcp-config`, so that the server in `mcp_config` is the only one it loads.
    pub strict_mcp: bool,
}

impl std::fmt::Debug for ToolAccess {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // the values are the token: only the names are shown
        write!(f, "ToolAccess {{ mcp_config: {:?}, env: {:?} }}", self.mcp_config, self.env.iter().map(|(k, _)| k.as_str()).collect::<Vec<_>>())
    }
}

/// Says what tools a session gets. `None`: the session has none of Dream Command's own (it is not an agent).
pub trait ToolAccessProvider: Send + Sync {
    fn access_for(&self, spec: &StartSpec) -> Option<ToolAccess>;
}

pub trait BackendFactory: Send + Sync {
    /// Start a process for a session. An error is why it could not.
    fn start(&self, spec: &StartSpec, sink: BackendSink) -> Result<Arc<dyn SessionBackend>, String>;

    /// What the approval gate cannot hold on the sessions this factory starts (ADR 0019 and 0020), for the screen that offers a
    /// Deny to say where it would not be kept. The default is not "nothing": a backend that has not said is not taken for one
    /// that holds everything.
    fn gate_limits(&self) -> Vec<GateLimit> {
        vec![GateLimit { what: "anything", why: "this backend has not said what the approval gate cannot hold on it" }]
    }
}

/// A request that waits for the owner: its id, the tool, and the preview.
pub(crate) type Waiting = (String, String, Option<String>);

/// One approval is put to the owner at a time, in the order the server made them (ADR 0020 decision 8). A request that has just arrived
/// joins the back of the queue; when nothing is out, the front of the queue is what is put forward, which is the arrival only if nothing
/// was waiting. An answer clears `announced` before the promotion that follows it is handled, so a request can arrive inside that gap:
/// it must not be put forward ahead of one that was already waiting. Returns the request to say to the owner, if any.
pub(crate) fn put_forward(announced: &mut Option<String>, queued: &mut std::collections::VecDeque<Waiting>, arrived: Option<Waiting>) -> Option<Waiting> {
    queued.extend(arrived);
    if announced.is_some() {
        return None;
    }
    let next = queued.pop_front()?;
    *announced = Some(next.0.clone());
    Some(next)
}

#[cfg(test)]
mod put_forward_tests {
    use super::*;
    use std::collections::VecDeque;

    fn waiting(id: &str) -> Waiting {
        (id.to_string(), "Bash".to_string(), None)
    }

    #[test]
    fn a_request_that_arrives_when_one_is_already_waiting_is_put_forward_after_it_not_before() {
        let (mut announced, mut queued) = (None, VecDeque::from([waiting("b")]));
        let out = put_forward(&mut announced, &mut queued, Some(waiting("c")));
        assert_eq!(out.map(|w| w.0), Some("b".to_string()), "b was made first");
        assert_eq!(announced.as_deref(), Some("b"));
        assert_eq!(queued.iter().map(|w| w.0.as_str()).collect::<Vec<_>>(), vec!["c"]);
    }

    #[test]
    fn only_one_is_out_at_a_time_and_a_promotion_with_one_out_puts_nothing_more() {
        let (mut announced, mut queued) = (Some("a".to_string()), VecDeque::new());
        assert!(put_forward(&mut announced, &mut queued, Some(waiting("b"))).is_none());
        assert!(put_forward(&mut announced, &mut queued, None).is_none());
        assert_eq!(announced.as_deref(), Some("a"));
        assert_eq!(queued.len(), 1);
        announced = None;
        assert_eq!(put_forward(&mut announced, &mut queued, None).map(|w| w.0), Some("b".to_string()));
    }

    #[test]
    fn a_request_that_arrives_when_nothing_is_out_and_nothing_waits_is_put_forward_at_once() {
        let (mut announced, mut queued) = (None, VecDeque::new());
        assert_eq!(put_forward(&mut announced, &mut queued, Some(waiting("a"))).map(|w| w.0), Some("a".to_string()));
        assert!(queued.is_empty());
    }
}

