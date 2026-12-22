//! The part of the Model Context Protocol the hand-off tools need (ADR 0022): JSON-RPC 2.0 over HTTP POST, one request and
//! one JSON answer. Pure: text in, text out; the server (`server.rs`) does the HTTP and knows who is calling.
//!
//! What the CLI sent in the 2026-12-16 run of the real Claude CLI (2.1.331) is what is served: `initialize`,
//! `notifications/initialized`, `tools/list` and `tools/call`; `server/discover` and anything else get "method not found",
//! which the CLI went on from.

use serde_json::{json, Value};

use super::tools::{ConnectionTools, HandoffTools, TOOLS};

/// The server's name, and so the prefix of every tool as the CLI names it: `mcp__dream-command__send_task`.
pub const SERVER_NAME: &str = "dream-command";
/// The longest request body served. A task is at most 16 KiB and a reply 64 KiB; JSON escaping can make them several times longer.
pub const MAX_BODY: usize = 512 * 1024;
/// The protocol versions this server says it speaks, newest first. A client that asks for another is told the newest.
const VERSIONS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];

/// What the server sends back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    /// A JSON-RPC response, as text.
    Json(String),
    /// A notification, or a response from the client: accepted, nothing to say (HTTP 202).
    Accepted,
}

fn error(id: Value, code: i64, message: &str) -> Answer {
    Answer::Json(json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}).to_string())
}

fn result(id: Value, result: Value) -> Answer {
    Answer::Json(json!({"jsonrpc": "2.0", "id": id, "result": result}).to_string())
}

/// One request of the agent `caller`, as text, with the hand-off tools only.
pub fn handle(tools: &HandoffTools, caller: &str, body: &str) -> Answer {
    handle_with(tools, None, caller, &|_| false, body)
}

/// One request of the agent `caller`, as text. `connections`: the owner's connections, whose tools the agent has beside the hand-off tools.
/// `permit`: whether the gate let this call through (ADR 0023 decision 11), asked once for a call to a tool the agent has and used up by
/// saying yes. The token says who is calling and is not that decision: a call to a connection's tool that is not permitted is refused.
pub fn handle_with(tools: &HandoffTools, connections: Option<&dyn ConnectionTools>, caller: &str, permit: &dyn Fn(&str) -> bool, body: &str) -> Answer {
    handle_with_session(tools, connections, caller, None, permit, body)
}

/// As `handle_with`, with the authenticated session identity supplied by the HTTP server.
pub fn handle_with_session(tools: &HandoffTools, connections: Option<&dyn ConnectionTools>, caller: &str, session_id: Option<&str>, permit: &dyn Fn(&str) -> bool, body: &str) -> Answer {
    if body.len() > MAX_BODY {
        return error(Value::Null, -32600, "the request is too large");
    }
    // a token whose agent was removed still opens a session, but it has no connection tools: what an agent was allowed is ignored once it is gone
    let connections = connections.filter(|_| tools.knows(caller));
    let Ok(message) = serde_json::from_str::<Value>(body) else {
        return error(Value::Null, -32700, "the request is not JSON");
    };
    let Value::Object(message) = message else {
        // a batch, or a bare value: the protocol version this server speaks has no batches
        return error(Value::Null, -32600, "one request at a time, as an object");
    };
    if message.get("jsonrpc") != Some(&json!("2.0")) {
        return error(message.get("id").cloned().unwrap_or(Value::Null), -32600, "a JSON-RPC 2.0 request");
    }
    let method = message.get("method").and_then(Value::as_str);
    let id = message.get("id").cloned();
    let (Some(method), Some(id)) = (method, id) else {
        // a notification (no id) or a response to something this server never asked
        return Answer::Accepted;
    };
    match method {
        "initialize" => {
            let asked = message.get("params").and_then(|p| p.get("protocolVersion")).and_then(Value::as_str);
            let version = VERSIONS.iter().find(|v| Some(**v) == asked).unwrap_or(&VERSIONS[0]);
            result(id, json!({"protocolVersion": version, "capabilities": {"tools": {}}, "serverInfo": {"name": SERVER_NAME, "version": env!("CARGO_PKG_VERSION")}}))
        }
        "ping" => result(id, json!({})),
        "tools/list" => {
            let mut list: Vec<Value> = TOOLS
                .iter()
                .map(|t| json!({"name": t.name, "description": t.description, "inputSchema": serde_json::from_str::<Value>(t.schema).expect("a tool's schema is JSON")}))
                .collect();
            if let Some(connections) = connections {
                list.extend(connections.offered_to(caller).into_iter().map(|t| json!({"name": t.name, "description": t.description, "inputSchema": t.schema})));
            }
            result(id, json!({"tools": list}))
        }
        "tools/call" => {
            let params = message.get("params").cloned().unwrap_or(Value::Null);
            let Some(name) = params.get("name").and_then(Value::as_str) else {
                return error(id, -32602, "tools/call needs the name of a tool");
            };
            let arguments = params.get("arguments").cloned().unwrap_or(Value::Null);
            if !TOOLS.iter().any(|t| t.name == name) {
                // a tool of a connection, or none: the answer for a tool that is not the agent's is the answer for a tool that is not there
                let Some(connections) = connections.filter(|c| c.offered_to(caller).iter().any(|t| t.name == name)) else {
                    return error(id, -32602, &format!("there is no tool {name:?}"));
                };
                if !permit(name) {
                    return error(id, -32001, &format!("{name} was not run: the approval gate has not let this call through, and the agent's token alone does not run a connection's tool"));
                }
                return match connections.call_for(caller, name, arguments) {
                    Some(out) => {
                        let mut reply = json!({"content": out.content, "isError": out.is_error});
                        if let Some(structured) = out.structured {
                            reply["structuredContent"] = structured;
                        }
                        result(id, reply)
                    }
                    None => error(id, -32602, &format!("there is no tool {name:?}")),
                };
            }
            let output = tools.call_in_session(caller, session_id, name, arguments);
            result(id, json!({"content": [{"type": "text", "text": output.text}], "isError": output.is_error}))
        }
        other => error(id, -32601, &format!("method not found: {other}")),
    }
}
