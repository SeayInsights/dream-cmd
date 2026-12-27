//! Agent Client Protocol (JSON-RPC 2.0 over stdio) framing, builders, MCP translation, and approval-gate tool mapping
//! for `grok agent stdio` (ADR 0009, ADR 0027). Measured against Grok 1.0.116 on Windows.


use serde_json::{json, Value};

use crate::supervisor::backend::ToolAccess;

pub use crate::supervisor::acp::{
    classify, error, id_key, initialize, permission_answer, permission_cancelled, request, session_cancel, session_prompt, text_of_update, turn_end, Message, PermissionInfo, METHOD_NOT_FOUND,
};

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

/// Appends the agent's instructions. `_meta.rules` is added to Grok's own prompt.
/// `systemPromptOverride` would replace that prompt, so it is not used.
fn attach_instructions(params: &mut Value, instructions: Option<&str>) {
    if let Some(text) = instructions.filter(|t| !t.trim().is_empty()) {
        params["_meta"] = json!({"rules": text});
    }
}

/// Selects the session model. Grok 1.0.116 accepts `session/set_config_option` with `configId: "model"`
/// and a string value. `session/set_model` is not what that build answered.
pub fn session_set_model(id: u64, session_id: &str, model: &str) -> String {
    request(id, "session/set_config_option", json!({"sessionId": session_id, "configId": "model", "value": model}))
}

/// Converts Dream Command's `ToolAccess` into ACP's `mcpServers` array. Only `access.env` expands `${VAR}`.
pub fn acp_mcp_servers(access: &ToolAccess) -> Result<Vec<Value>, String> {
    crate::supervisor::acp::mcp_servers(access, "Grok", &["http", "sse"])
}

pub fn parse_permission(params: &Value) -> PermissionInfo {
    let options = params.get("options").and_then(Value::as_array);
    let allow_option = options
        .and_then(|opts| opts.iter().find(|o| o.get("kind").and_then(Value::as_str) == Some("allow_once")))
        .and_then(|o| o.get("optionId").and_then(Value::as_str))
        .unwrap_or("allow-once")
        .to_string();
    let deny_option = options
        .and_then(|opts| opts.iter().find(|o| o.get("kind").and_then(Value::as_str) == Some("reject_once")))
        .and_then(|o| o.get("optionId").and_then(Value::as_str))
        .unwrap_or("reject-once")
        .to_string();
    let tool_call = params.get("toolCall").unwrap_or(&Value::Null);
    PermissionInfo { tool: normalize_tool(tool_call), detail: crate::supervisor::backend::summarize_tool_input(tool_call), allow_option, deny_option }
}

/// Maps a Grok ACP `toolCall` onto the approval gate's names.
///
/// Grok 1.0.116 puts the tool's own name at `_meta["x.ai/tool"].name` (`write`) and the ACP `kind` separately (`edit`).
/// The object often has no top-level `name`. An MCP call with a server and a tool becomes `mcp__<server>__<tool>`.
pub fn normalize_tool(tool_call: &Value) -> String {
    // The key is `x.ai/tool`. JSON Pointer treats `/` as a separator, so the slash is written `~1`.
    let meta_name = tool_call.pointer("/_meta/x.ai~1tool/name").and_then(Value::as_str).unwrap_or("").trim();
    let top_name = tool_call.get("name").and_then(Value::as_str).unwrap_or("").trim();
    let name = if !meta_name.is_empty() { meta_name } else { top_name };
    if matches!(name, "call_mcp_tool" | "mcp" | "CallMcpTool") {
        if let Some(mapped) = mcp_tool_name(tool_call) {
            return mapped;
        }
    }
    match name {
        "read" | "read_file" | "grep" | "glob" | "list_dir" => "Read".to_string(),
        "write" | "write_file" => "Write".to_string(),
        "edit" | "search_replace" | "str_replace" | "delete" | "delete_file" => "Edit".to_string(),
        "bash" | "shell" | "run_terminal_cmd" | "run_terminal_command" | "run_command" => "Bash".to_string(),
        "web_search" | "search" | "x_keyword_search" | "x_semantic_search" => "WebSearch".to_string(),
        "web_fetch" | "read_url" | "read_url_content" => "WebFetch".to_string(),
        "agent" | "task" | "spawn_subagent" => "Agent".to_string(),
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

fn mcp_tool_name(tool_call: &Value) -> Option<String> {
    let args = tool_call.get("rawInput").or_else(|| tool_call.get("args"))?;
    let server = ["ServerName", "server", "serverName"].iter().find_map(|k| args.get(*k).and_then(Value::as_str)).unwrap_or("").trim();
    let tool = ["ToolName", "tool", "toolName"].iter().find_map(|k| args.get(*k).and_then(Value::as_str)).unwrap_or("").trim();
    (!server.is_empty() && !tool.is_empty()).then(|| format!("mcp__{server}__{tool}"))
}
