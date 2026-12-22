//! Stand-in for `grok agent --no-leader stdio`, for the Grok backend's tests (ADR 0027).
//!
//! Speaks the ACP messages measured against Grok 1.0.116: `initialize`, `session/new`, `session/load`,
//! `session/set_config_option`, `session/prompt`, `session/cancel`, and `session/request_permission`
//! with a numeric id and `allow_once` / `reject_once` options. The tool name is `_meta["x.ai/tool"].name`.
//!
//! Records argv, env var names (never values), and received params in `received.jsonl` in its cwd.

use std::io::{BufRead, Write};
use std::sync::mpsc;

use serde_json::{json, Value};

fn emit(line: &Value) {
    let out = std::io::stdout();
    let mut out = out.lock();
    let _ = writeln!(out, "{line}");
    let _ = out.flush();
}

fn note(what: Value) {
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open("received.jsonl") {
        let _ = writeln!(f, "{what}");
    }
}

fn respond(id: &Value, result: Value) {
    emit(&json!({"jsonrpc": "2.0", "id": id, "result": result}));
}

fn error(id: &Value, code: i64, message: &str) {
    emit(&json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}));
}

fn text_chunk(session_id: &str, text: &str) {
    emit(&json!({
        "jsonrpc": "2.0",
        "method": "session/update",
        "params": {"sessionId": session_id, "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}}}
    }));
}

fn input() -> mpsc::Receiver<Option<Value>> {
    let (send, lines) = mpsc::channel::<Option<Value>>();
    std::thread::spawn(move || {
        let stdin = std::io::stdin();
        for line in stdin.lock().lines() {
            let Ok(line) = line else { break };
            let _ = send.send(Some(serde_json::from_str::<Value>(line.trim()).unwrap_or(Value::Null)));
        }
        let _ = send.send(None);
    });
    lines
}

fn load_sessions() -> Vec<String> {
    std::fs::read_to_string(".fake_grok_sessions").map(|t| t.lines().map(str::to_string).collect()).unwrap_or_default()
}

fn save_session(id: &str) {
    let mut sessions = load_sessions();
    if !sessions.iter().any(|s| s == id) {
        sessions.push(id.to_string());
        let _ = std::fs::write(".fake_grok_sessions", sessions.join("\n"));
    }
}

fn same_id(got: &Value, expected: u64) -> bool {
    got.as_u64() == Some(expected) || got.as_i64() == Some(expected as i64)
}

fn perm_request(rpc_id: u64, session_id: &str, tool_name: &str, kind: &str, raw_input: Value) {
    emit(&json!({
        "jsonrpc": "2.0",
        "id": rpc_id,
        "method": "session/request_permission",
        "params": {
            "sessionId": session_id,
            "toolCall": {
                "toolCallId": format!("call-{rpc_id}"),
                "kind": kind,
                "rawInput": raw_input,
                "_meta": {"x.ai/tool": {"name": tool_name, "kind": kind}}
            },
            "options": [
                {"optionId": "allow-edits-session", "name": "Allow for the session", "kind": "allow_always"},
                {"optionId": "allow-once", "name": "Yes", "kind": "allow_once"},
                {"optionId": "reject-once", "name": "No", "kind": "reject_once"}
            ]
        }
    }));
}

fn verdict(option_id: &str) -> &str {
    if option_id == "allow-once" { "allow" } else { "deny" }
}

fn wait_for_permission(lines: &mpsc::Receiver<Option<Value>>, expected: u64, session_id: &str) -> Result<String, ()> {
    loop {
        match lines.recv() {
            Ok(Some(msg)) => {
                if msg.get("method").and_then(Value::as_str) == Some("session/cancel")
                    && msg.get("params").and_then(|p| p.get("sessionId")).and_then(Value::as_str) == Some(session_id)
                {
                    return Err(());
                }
                if msg.get("id").is_some_and(|id| same_id(id, expected)) {
                    let opt = msg.pointer("/result/outcome/optionId").and_then(Value::as_str).unwrap_or("reject-once");
                    return Ok(verdict(opt).to_string());
                }
            }
            _ => return Err(()),
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let env_names: Vec<String> = std::env::vars().map(|(k, _)| k).collect();
    note(json!({"event": "start", "args": args, "env_names": env_names}));

    let lines = input();
    let mut session_id = String::new();
    let mut next_perm: u64 = 1;
    let mut next_session: u64 = 1;
    let mut model = "grok-4.7".to_string();

    while let Ok(Some(msg)) = lines.recv() {
        let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
        let id = msg.get("id").cloned().unwrap_or(Value::Null);
        let params = msg.get("params").cloned().unwrap_or(Value::Null);
        match method {
            "initialize" => {
                note(json!({"event": "initialize"}));
                respond(&id, json!({"protocolVersion": 1, "agentCapabilities": {"loadSession": true, "mcpCapabilities": {"http": true, "sse": true}}}));
            }
            "session/new" => {
                let sid = format!("fake-grok-{}", next_session);
                next_session += 1;
                session_id = sid.clone();
                save_session(&sid);
                note(json!({"event": "session/new", "session_id": sid, "params": params}));
                respond(&id, json!({"sessionId": sid, "models": {"currentModelId": model}, "configOptions": [{"id": "model"}]}));
            }
            "session/load" => {
                let requested = params.get("sessionId").and_then(Value::as_str).unwrap_or("").to_string();
                note(json!({"event": "session/load", "params": params}));
                if load_sessions().iter().any(|s| s == &requested) {
                    session_id = requested.clone();
                    text_chunk(&session_id, "REPLAYED_HISTORY_SHOULD_NOT_APPEAR");
                    respond(&id, json!({"sessionId": session_id}));
                } else {
                    error(&id, -32002, &format!("Session not found: {requested}"));
                }
            }
            "session/set_config_option" => {
                if params.get("configId").and_then(Value::as_str) == Some("model") {
                    if let Some(m) = params.get("value").and_then(Value::as_str) {
                        model = m.to_string();
                    }
                }
                note(json!({"event": "session/set_config_option", "model": model, "params": params}));
                respond(&id, json!({"configOptions": [{"id": "model", "currentValue": model}]}));
            }
            "session/prompt" => {
                let text = params.pointer("/prompt/0/text").and_then(Value::as_str).unwrap_or("").to_string();
                note(json!({"event": "session/prompt", "text": text}));
                if text == "die" {
                    eprintln!("fatal crash api_key=sk-super-secret-value-1234567890");
                    std::process::exit(42);
                } else if let Some(rest) = text.strip_prefix("say ") {
                    text_chunk(&session_id, rest);
                    text_chunk(&session_id, " ");
                    respond(&id, json!({"stopReason": "end_turn"}));
                } else if text == "model" {
                    text_chunk(&session_id, &model);
                    respond(&id, json!({"stopReason": "end_turn"}));
                } else if let Some(tool) = text.strip_prefix("ask ") {
                    let rpc = next_perm;
                    next_perm += 1;
                    let (raw_name, kind, args) = match tool {
                        "Edit" => ("edit", "edit", json!({"file_path": "f.txt"})),
                        "Write" => ("write", "edit", json!({"file_path": "f.txt", "content": "x"})),
                        "Bash" => ("bash", "execute", json!({"command": "echo hi"})),
                        other => (other, "execute", json!({})),
                    };
                    perm_request(rpc, &session_id, raw_name, kind, args);
                    match wait_for_permission(&lines, rpc, &session_id) {
                        Ok(word) => {
                            text_chunk(&session_id, &format!("{tool} {word} "));
                            respond(&id, json!({"stopReason": "end_turn"}));
                        }
                        Err(()) => respond(&id, json!({"stopReason": "cancelled"})),
                    }
                } else if text == "two-asks" {
                    let r1 = next_perm;
                    next_perm += 1;
                    let r2 = next_perm;
                    next_perm += 1;
                    perm_request(r1, &session_id, "write", "edit", json!({"file_path": "a.txt"}));
                    perm_request(r2, &session_id, "bash", "execute", json!({"command": "echo two"}));
                    let mut got = std::collections::HashMap::new();
                    while got.len() < 2 {
                        match lines.recv() {
                            Ok(Some(m)) => {
                                if let Some(rid) = m.get("id").and_then(Value::as_u64) {
                                    if rid == r1 || rid == r2 {
                                        let opt = m.pointer("/result/outcome/optionId").and_then(Value::as_str).unwrap_or("reject-once");
                                        got.insert(rid, verdict(opt).to_string());
                                    }
                                }
                            }
                            _ => break,
                        }
                    }
                    text_chunk(&session_id, &format!("first={} second={} ", got.get(&r1).map(String::as_str).unwrap_or("none"), got.get(&r2).map(String::as_str).unwrap_or("none")));
                    respond(&id, json!({"stopReason": "end_turn"}));
                } else {
                    text_chunk(&session_id, &format!("echo:{text}"));
                    respond(&id, json!({"stopReason": "end_turn"}));
                }
            }
            "session/cancel" => note(json!({"event": "session/cancel"})),
            _ => {
                if !id.is_null() {
                    error(&id, -32601, "Method not found");
                }
            }
        }
    }
}
