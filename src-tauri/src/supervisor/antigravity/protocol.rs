//! Agent Client Protocol (JSON-RPC 2.0 over stdio) framing, builders, MCP translation, and approval-gate tool mapping
//! for `agy acp` (ADR 0009, ADR 0028).


use serde_json::{json, Value};

use crate::supervisor::backend::{summarize_tool_input, ToolAccess};

pub use crate::supervisor::acp::{
    classify, error, id_key, initialize, permission_answer, permission_cancelled, request, session_cancel, session_prompt, text_of_update, turn_end, Message, PermissionInfo, METHOD_NOT_FOUND,
};

// ---- outbound JSON-RPC builders ---------------------------------------------------------------------------------------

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

// ---- MCP server translation -------------------------------------------------------------------------------------------

/// Converts Dream Command's `ToolAccess` (written for Claude's `--mcp-config` object shape with `${VAR}` placeholders) into
/// ACP's `mcpServers` array shape. Only `access.env` is consulted when expanding `${VAR}`, never the host process env.
pub fn acp_mcp_servers(access: &ToolAccess) -> Result<Vec<Value>, String> {
    crate::supervisor::acp::mcp_servers(access, "Antigravity", &["http"])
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
