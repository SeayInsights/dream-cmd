//! Agent Client Protocol (JSON-RPC 2.0 over stdio) framing, builders, MCP translation, and approval-gate tool mapping
//! for `agy acp` (ADR 0009, ADR 0028).

use std::collections::HashMap;

use serde_json::{json, Value};

use crate::supervisor::backend::{summarize_tool_input, ToolAccess};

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

/// Converts a JSON-RPC id to a stable suffix string for supervisor request ids.
pub fn id_key(id: &Value) -> String {
    match id {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

// ---- outbound JSON-RPC builders ---------------------------------------------------------------------------------------

pub fn request(id: u64, method: &str, params: Value) -> String {
    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}).to_string()
}

pub fn error(id: &Value, code: i64, message: &str) -> String {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}).to_string()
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

pub fn session_new(id: u64, cwd: &str, mcp_servers: &[Value], instructions: Option<&str>) -> String {
    let mut params = json!({"cwd": cwd, "mcpServers": mcp_servers});
    attach_instructions(&mut params, instructions);
    request(id, "session/new", params)
}

pub fn session_load(id: u64, session_id: &str, cwd: &str, mcp_servers: &[Value], instructions: Option<&str>) -> String {
    let mut params = json!({"sessionId": session_id, "cwd": cwd, "mcpServers": mcp_servers});
    attach_instructions(&mut params, instructions);
    request(id, "session/load", params)
}

fn attach_instructions(params: &mut Value, instructions: Option<&str>) {
    if let Some(text) = instructions.filter(|t| !t.trim().is_empty()) {
        params["_meta"] = json!({"antigravity": {"systemPrompt": {"append": text}}});
    }
}

pub fn session_set_model(id: u64, session_id: &str, model: &str) -> String {
    request(id, "session/set_model", json!({"sessionId": session_id, "modelId": model}))
}

pub fn session_prompt(id: u64, session_id: &str, text: &str) -> String {
    request(id, "session/prompt", json!({"sessionId": session_id, "prompt": [{"type": "text", "text": text}]}))
}

pub fn session_cancel(session_id: &str) -> String {
    json!({"jsonrpc": "2.0", "method": "session/cancel", "params": {"sessionId": session_id}}).to_string()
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

// ---- MCP server translation -------------------------------------------------------------------------------------------

/// Converts Dream Command's `ToolAccess` (written for Claude's `--mcp-config` object shape with `${VAR}` placeholders) into
/// ACP's `mcpServers` array shape. Only `access.env` is consulted when expanding `${VAR}`, never the host process env.
pub fn acp_mcp_servers(access: &ToolAccess) -> Result<Vec<Value>, String> {
    let config: Value = serde_json::from_str(&access.mcp_config).map_err(|e| format!("the MCP configuration is not valid JSON: {e}"))?;
    let Some(servers) = config.get("mcpServers").and_then(Value::as_object) else {
        return Ok(Vec::new());
    };
    let env: HashMap<&str, &str> = access.env.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let mut out = Vec::new();
    for (name, spec) in servers {
        let server_type = spec.get("type").and_then(Value::as_str).unwrap_or("http");
        if server_type != "http" {
            return Err(format!("MCP server {name:?} has unsupported transport {server_type:?} for Antigravity ACP"));
        }
        let url = spec.get("url").and_then(Value::as_str).ok_or_else(|| format!("MCP server {name:?} is missing its url"))?;
        let mut headers = Vec::new();
        if let Some(map) = spec.get("headers").and_then(Value::as_object) {
            for (h_name, h_val) in map {
                let raw = h_val.as_str().ok_or_else(|| format!("header {h_name:?} for MCP server {name:?} is not a string"))?;
                let expanded = expand_vars(raw, &env)?;
                headers.push(json!({"name": h_name, "value": expanded}));
            }
        }
        out.push(json!({"name": name, "type": "http", "url": url, "headers": headers}));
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

// ---- inbound updates, turn end, and permission mapping ----------------------------------------------------------------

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

pub fn parse_permission(params: &Value) -> PermissionInfo {
    let options = params.get("options").and_then(Value::as_array);
    let allow_option = options
        .and_then(|opts| opts.iter().find(|o| o.get("kind").and_then(Value::as_str) == Some("allow_once")))
        .and_then(|o| o.get("optionId").and_then(Value::as_str))
        .unwrap_or("allow")
        .to_string();
    let deny_option = options
        .and_then(|opts| opts.iter().find(|o| o.get("kind").and_then(Value::as_str) == Some("reject_once")))
        .and_then(|o| o.get("optionId").and_then(Value::as_str))
        .unwrap_or("deny")
        .to_string();

    let tool_call = params.get("toolCall").unwrap_or(&Value::Null);
    let tool = normalize_tool(tool_call);
    let detail = summarize_tool_input(tool_call);
    PermissionInfo { tool, detail, allow_option, deny_option }
}

/// Maps an ACP `toolCall` object to the approval gate's tool name.
/// - `call_mcp_tool` becomes `mcp__<ServerName>__<ToolName>` so hand-offs (`Capability::Handoffs`) and connections
///   (`Capability::Connections` / `connection_of`) work identically across Claude and Antigravity.
/// - Built-in Antigravity tools map to canonical gate names (`Read`, `Write`, `Edit`, `Bash`, `WebFetch`).
/// - Non-empty unknown names are preserved verbatim so unknown-tool policies apply.
/// - Empty names fall back to ACP `kind` only when recognized.
pub fn normalize_tool(tool_call: &Value) -> String {
    let name = tool_call.get("name").and_then(Value::as_str).unwrap_or("").trim();
    if name == "call_mcp_tool" {
        let args = tool_call.get("args").or_else(|| tool_call.get("rawInput"));
        let server = args.and_then(|a| a.get("ServerName")).and_then(Value::as_str).unwrap_or("").trim();
        let tool_name = args.and_then(|a| a.get("ToolName")).and_then(Value::as_str).unwrap_or("").trim();
        if !server.is_empty() && !tool_name.is_empty() {
            return format!("mcp__{server}__{tool_name}");
        }
        return "call_mcp_tool".to_string();
    }
    match name {
        "read_file" | "view_file" | "list_dir" | "find_by_name" | "grep_search" => "Read".to_string(),
        "write_file" => "Write".to_string(),
        "edit_file" | "replace_file_content" | "multi_replace_file_content" | "delete_file" => "Edit".to_string(),
        "run_command" | "send_command_input" | "command_status" => "Bash".to_string(),
        "search_web" | "read_url_content" => "WebFetch".to_string(),
        "" => match tool_call.get("kind").and_then(Value::as_str).unwrap_or("") {
            "read" | "search" => "Read".to_string(),
            "edit" | "delete" => "Edit".to_string(),
            "execute" => "Bash".to_string(),
            "fetch" => "WebFetch".to_string(),
            other if !other.is_empty() => other.to_string(),
            _ => "unknown".to_string(),
        },
        other => other.to_string(),
    }
}
