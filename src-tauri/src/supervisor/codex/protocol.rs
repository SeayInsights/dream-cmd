//! What the Codex app server says and how it is answered (ADR 0009, ADR 0020): JSON-RPC 2.0 over lines, as the
//! generated schema of codex-cli 0.154.0 describes it (`codex app-server generate-json-schema`).
//!
//! Lines are framed by `claude::stream::LineFramer` (the same limit and the same refusal of an overlong line). Here a
//! line is sorted into what it is, and the lines this host writes are made.

use serde_json::{json, Value};

/// What one line the server printed is.
#[derive(Debug, Clone, PartialEq)]
pub enum Message {
    /// The answer to a request this host made.
    Response { id: Value, result: Value },
    /// The server refused a request this host made.
    Error { id: Value, code: i64, message: String },
    /// Something the server says that nobody answers (`item/agentMessage/delta`, `turn/completed`, ...).
    Notification { method: String, params: Value },
    /// A request the server puts to this host, which waits for an answer (an approval, a question).
    Request { id: Value, method: String, params: Value },
    /// A line that is not a JSON-RPC message this host can use. It is never taken for text of the agent.
    Unreadable { why: String },
}

/// Sorts a line. A message with a `method` and an `id` is a request to this host; with a `method` alone, a notification;
/// with an `id` and a `result` or an `error`, an answer.
pub fn classify(line: &str) -> Message {
    let value: Value = match serde_json::from_str(line) {
        Ok(v) => v,
        Err(e) => return Message::Unreadable { why: format!("not JSON: {e}") },
    };
    let Some(object) = value.as_object() else {
        return Message::Unreadable { why: "not a JSON object".to_string() };
    };
    let params = object.get("params").cloned().unwrap_or(Value::Null);
    match (object.get("method").and_then(Value::as_str), object.get("id")) {
        (Some(method), Some(id)) if is_id(id) => Message::Request { id: id.clone(), method: method.to_string(), params },
        (Some(method), None) => Message::Notification { method: method.to_string(), params },
        (Some(_), Some(_)) => Message::Unreadable { why: "a request whose id is neither a number nor a string".to_string() },
        (None, Some(id)) if is_id(id) => {
            if let Some(result) = object.get("result") {
                Message::Response { id: id.clone(), result: result.clone() }
            } else if let Some(error) = object.get("error") {
                let code = error.get("code").and_then(Value::as_i64).unwrap_or(0);
                let message = error.get("message").and_then(Value::as_str).unwrap_or("the server gave no reason").to_string();
                Message::Error { id: id.clone(), code, message }
            } else {
                Message::Unreadable { why: "an id with neither a result nor an error".to_string() }
            }
        }
        _ => Message::Unreadable { why: "neither a method nor an answer".to_string() },
    }
}

fn is_id(id: &Value) -> bool {
    id.is_string() || id.is_i64() || id.is_u64()
}

// ---- the lines this host writes -------------------------------------------------------------------------------------

pub fn request(id: u64, method: &str, params: Value) -> String {
    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}).to_string()
}

pub fn notification(method: &str) -> String {
    json!({"jsonrpc": "2.0", "method": method}).to_string()
}

pub fn result(id: &Value, result: Value) -> String {
    json!({"jsonrpc": "2.0", "id": id, "result": result}).to_string()
}

pub fn error(id: &Value, code: i64, message: &str) -> String {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}).to_string()
}

/// JSON-RPC's own code for a method the receiver does not have.
pub const METHOD_NOT_FOUND: i64 = -32601;

pub fn initialize(id: u64) -> String {
    request(id, "initialize", json!({"clientInfo": {"name": "dream-command", "title": null, "version": env!("CARGO_PKG_VERSION")}}))
}

pub fn user_turn(id: u64, thread_id: &str, text: &str) -> String {
    request(id, "turn/start", json!({"threadId": thread_id, "input": [{"type": "text", "text": text, "text_elements": []}]}))
}

pub fn interrupt_turn(id: u64, thread_id: &str, turn_id: &str) -> String {
    request(id, "turn/interrupt", json!({"threadId": thread_id, "turnId": turn_id}))
}

// ---- the requests the server puts to this host -----------------------------------------------------------------------

/// What an approval request is, in the gate's own vocabulary (`gate::policy` knows `Bash` and `Edit`), so that the same rule
/// decides the same action whichever backend asks (ADR 0009: the gate sits above the interface).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Asked {
    /// A command to run, or input to a terminal it started: the gate's `Bash`.
    Command,
    /// A change to files: the gate's `Edit`.
    FileChange,
    /// A request this host does not handle: what it is, for the words that say it was declined.
    Unhandled { what: String },
}

impl Asked {
    pub fn tool(&self) -> Option<&'static str> {
        match self {
            Asked::Command => Some("Bash"),
            Asked::FileChange => Some("Edit"),
            Asked::Unhandled { .. } => None,
        }
    }
}

pub fn asked(method: &str, params: &Value) -> Asked {
    match method {
        // `kind` is `command` or `writeStdin`; either way a command is being run, and both are the gate's `Bash`
        "item/commandExecution/requestApproval" => Asked::Command,
        "item/fileChange/requestApproval" => Asked::FileChange,
        "item/permissions/requestApproval" => Asked::Unhandled { what: "a request for more permissions (network or file access beyond the sandbox)".to_string() },
        "item/tool/requestUserInput" => Asked::Unhandled { what: "a question for the person at the keyboard".to_string() },
        "mcpServer/elicitation/request" => Asked::Unhandled { what: "an MCP server's request for input".to_string() },
        "item/tool/call" => Asked::Unhandled { what: "a call of a tool this host does not provide".to_string() },
        "applyPatchApproval" | "execCommandApproval" => Asked::Unhandled { what: format!("an approval in the older protocol ({method})") },
        other => {
            let _ = params;
            Asked::Unhandled { what: format!("a request this host does not know ({other})") }
        }
    }
}

/// The answer that says no, in the shape each kind of request takes, for a request this host does not handle. `None`: there is
/// no answer in the protocol's own shape that means "no", and the request is refused as a method this host does not have.
pub fn decline(method: &str) -> Option<Value> {
    match method {
        "item/permissions/requestApproval" => Some(json!({"permissions": {}})),
        "item/tool/requestUserInput" => Some(json!({"answers": {}})),
        "mcpServer/elicitation/request" => Some(json!({"action": "decline"})),
        "item/tool/call" => Some(json!({"contentItems": [], "success": false})),
        "applyPatchApproval" | "execCommandApproval" => Some(json!({"decision": "denied"})),
        _ => None,
    }
}

/// The answer to a command or file-change approval. A refusal is `decline`: the agent is told and the turn goes on, which is
/// what a Deny means (`cancel` would also end the turn, which the owner did not ask for).
pub fn approval_answer(allow: bool) -> Value {
    json!({"decision": if allow { "accept" } else { "decline" }})
}

// ---- what the notifications carry -----------------------------------------------------------------------------------------

/// The id of the command or file change an `item/started` or `item/completed` is about. Other items (the user's message, the
/// agent's words, its reasoning) are not what an owner's approval is about.
pub fn item_of(params: &Value) -> Option<String> {
    let item = params.get("item")?;
    let kind = item.get("type").and_then(Value::as_str)?;
    if kind != "commandExecution" && kind != "fileChange" {
        return None;
    }
    Some(item.get("id").and_then(Value::as_str)?.to_string())
}

pub fn text_of_delta(params: &Value) -> Option<&str> {
    params.get("delta").and_then(Value::as_str)
}

/// How a turn ended, from `turn/completed`: whether it went well, and the server's own words when it did not.
pub fn turn_end(params: &Value) -> (bool, Option<String>) {
    let turn = params.get("turn").unwrap_or(&Value::Null);
    match turn.get("status").and_then(Value::as_str) {
        Some("completed") => (true, None),
        Some("interrupted") => (false, Some("the turn was interrupted".to_string())),
        Some("failed") => {
            let words = turn.get("error").and_then(|e| e.get("message")).and_then(Value::as_str).unwrap_or("the server gave no reason");
            (false, Some(words.to_string()))
        }
        other => (false, Some(format!("the turn ended with a status this host does not know ({})", other.unwrap_or("none")))),
    }
}
