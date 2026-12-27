//! The ACP JSON-RPC 2.0 messages that are the same for every provider `acp_backend` runs (ADR 0009).
//!
//! What differs (the session and model calls, the MCP shape, the tool names) stays in each provider's `protocol`.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::supervisor::backend::ToolAccess;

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

pub fn initialize(id: u64) -> String {
    request(
        id,
        "initialize",
        json!({
            "protocolVersion": 1,
            "clientCapabilities": {},
            "clientInfo": {"name": "dream-command", "version": env!("CARGO_PKG_VERSION")},
        }),
    )
}

pub fn session_prompt(id: u64, session_id: &str, text: &str) -> String {
    request(id, "session/prompt", json!({"sessionId": session_id, "prompt": [{"type": "text", "text": text}]}))
}

pub fn session_cancel(session_id: &str) -> String {
    json!({"jsonrpc": "2.0", "method": "session/cancel", "params": {"sessionId": session_id}}).to_string()
}

/// Extracts streamed text from `session/update` notifications carrying `agent_message_chunk`.
pub fn text_of_update(params: &Value) -> Option<&str> {
    let update = params.get("update")?;
    if update.get("sessionUpdate").and_then(Value::as_str)? != "agent_message_chunk" {
        return None;
    }
    let content = update.get("content")?;
    if content.get("type").and_then(Value::as_str)? != "text" {
        return None;
    }
    content.get("text").and_then(Value::as_str)
}

/// Maps a `session/prompt` result into `(ok, reason)`.
pub fn turn_end(result: &Value) -> (bool, Option<String>) {
    match result.get("stopReason").and_then(Value::as_str) {
        Some("end_turn") => (true, None),
        Some("cancelled") => (false, Some("the turn was interrupted".to_string())),
        Some(other) => (false, Some(format!("the turn ended with stop reason: {other}"))),
        None => (false, Some("the turn ended without a stop reason".to_string())),
    }
}

/// Parsed fields from an incoming `session/request_permission` request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermissionInfo {
    /// Tool name normalized into Dream Command's approval-gate vocabulary (`gate::policy`).
    pub tool: String,
    /// Concise preview of the tool arguments (sanitized and redacted).
    pub detail: Option<String>,
    /// Option id for `allow_once` (never `allow_always`).
    pub allow_option: String,
    /// Option id for `reject_once`.
    pub deny_option: String,
}

/// Converts Dream Command's `ToolAccess` (written for Claude's `--mcp-config` object shape with `${VAR}` placeholders) into ACP's
/// `mcpServers` array. Only `access.env` expands `${VAR}`, never the host process environment. `provider` names the
/// backend in an error, and `transports` are the server types it can use (the first is the default for a server with no `type`).
pub fn mcp_servers(access: &ToolAccess, provider: &str, transports: &[&str]) -> Result<Vec<Value>, String> {
    let config: Value = serde_json::from_str(&access.mcp_config).map_err(|e| format!("the MCP configuration is not valid JSON: {e}"))?;
    let Some(servers) = config.get("mcpServers").and_then(Value::as_object) else {
        return Ok(Vec::new());
    };
    let env: HashMap<&str, &str> = access.env.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let mut out = Vec::new();
    for (name, spec) in servers {
        let server_type = spec.get("type").and_then(Value::as_str).unwrap_or(transports[0]);
        if !transports.contains(&server_type) {
            return Err(format!("MCP server {name:?} has unsupported transport {server_type:?} for {provider} ACP"));
        }
        let url = spec.get("url").and_then(Value::as_str).ok_or_else(|| format!("MCP server {name:?} is missing its url"))?;
        let mut headers = Vec::new();
        if let Some(map) = spec.get("headers").and_then(Value::as_object) {
            for (h_name, h_val) in map {
                let raw = h_val.as_str().ok_or_else(|| format!("header {h_name:?} for MCP server {name:?} is not a string"))?;
                headers.push(json!({"name": h_name, "value": expand_vars(raw, &env)?}));
            }
        }
        out.push(json!({"name": name, "type": server_type, "url": url, "headers": headers}));
    }
    Ok(out)
}

fn expand_vars(input: &str, env: &HashMap<&str, &str>) -> Result<String, String> {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(start) = rest.find("${") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let end = after.find('}').ok_or_else(|| "unclosed ${...} placeholder in MCP header".to_string())?;
        let key = &after[..end];
        let value = env.get(key).ok_or_else(|| format!("missing variable {key:?} for MCP header"))?;
        out.push_str(value);
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    Ok(out)
}

/// Maps each Dream Command `session_id` to the id `session/new` returned, in one JSON file of the provider's state folder.
/// Written through a temporary file and a rename. A file that exists but cannot be read is an error and is never overwritten.
pub struct SessionFile {
    file: PathBuf,
    provider: &'static str,
}

impl SessionFile {
    pub fn new(dir: &Path, file_name: &str, provider: &'static str) -> SessionFile {
        SessionFile { file: dir.join(file_name), provider }
    }

    pub fn get(&self, session_id: &str) -> Result<Option<String>, String> {
        Ok(self.read()?.get(session_id).cloned())
    }

    pub fn put(&self, session_id: &str, acp_session_id: &str) -> Result<(), String> {
        let mut all = self.read()?;
        all.insert(session_id.to_string(), acp_session_id.to_string());
        let provider = self.provider;
        if let Some(parent) = self.file.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("could not make the folder of the {provider} session record: {e}"))?;
        }
        let temp = self.file.with_extension("json.part");
        let text = serde_json::to_string_pretty(&all).map_err(|e| e.to_string())?;
        std::fs::write(&temp, text).map_err(|e| format!("could not write the {provider} session record: {e}"))?;
        std::fs::rename(&temp, &self.file).map_err(|e| format!("could not replace the {provider} session record: {e}"))
    }

    fn read(&self) -> Result<BTreeMap<String, String>, String> {
        let provider = self.provider;
        match std::fs::read_to_string(&self.file) {
            Ok(text) => serde_json::from_str(&text).map_err(|e| format!("the {provider} session record {} is not readable ({e}); it was left as it is", self.file.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
            Err(e) => Err(format!("the {provider} session record {} could not be read: {e}", self.file.display())),
        }
    }
}
