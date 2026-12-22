//! JSON-RPC framing for the Grok ACP backend.
//!
//! The process the backend runs is its own: the handshake, the tool names, and the MCP shape stay in that backend.
//! Classifying a line and writing a permission answer do not, so a protocol fix for those lands once.

use serde_json::{json, Value};

/// JSON-RPC's code for a method the receiver does not have.
pub const METHOD_NOT_FOUND: i64 = -32601;

/// What one line the server printed is.
#[derive(Debug, Clone, PartialEq)]
pub enum Message {
    Response { id: Value, result: Value },
    Error { id: Value, code: i64, message: String },
    Notification { method: String, params: Value },
    Request { id: Value, method: String, params: Value },
    Unreadable { why: String },
}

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

/// A JSON-RPC id as a stable suffix for a supervisor request id.
pub fn id_key(id: &Value) -> String {
    match id {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

pub fn request(id: u64, method: &str, params: Value) -> String {
    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}).to_string()
}

pub fn error(id: &Value, code: i64, message: &str) -> String {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}).to_string()
}

pub fn permission_answer(rpc_id: &Value, option_id: &str) -> String {
    json!({
        "jsonrpc": "2.0",
        "id": rpc_id,
        "result": {"outcome": {"outcome": "selected", "optionId": option_id}},
    })
    .to_string()
}

pub fn permission_cancelled(rpc_id: &Value) -> String {
    json!({
        "jsonrpc": "2.0",
        "id": rpc_id,
        "result": {"outcome": {"outcome": "cancelled"}},
    })
    .to_string()
}
