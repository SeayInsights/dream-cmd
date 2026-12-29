//! Stand-in for `agy acp --process-per-session`, for the Antigravity backend's tests (ADR 0028).
//!
//! Speaks the ACP JSON-RPC 2.0 messages measured against real `agy` 1.6.2 on Windows 11:
//! `initialize`, `session/new`, `session/load` (replaying prior history updates, or returning `-32002` when unknown),
//! `session/set_model`, `session/prompt`, `session/cancel`, and `session/request_permission` (with string request ids and
//! `allow_once`/`reject_once` options).
//!
//! Records argv, env var names (never values), and received handshake/prompt params in `received.jsonl` in its cwd.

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
        "params": {
            "sessionId": session_id,
            "update": {
                "sessionUpdate": "agent_message_chunk",
                "content": {"type": "text", "text": text},
            }
        }
    }));
}

fn user_chunk(session_id: &str, text: &str) {
    emit(&json!({
        "jsonrpc": "2.0",
        "method": "session/update",
        "params": {
            "sessionId": session_id,
            "update": {
                "sessionUpdate": "user_message_chunk",
                "content": {"type": "text", "text": text},
            }
        }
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
    std::fs::read_to_string(".fake_agy_sessions").map(|t| t.lines().map(str::to_string).collect()).unwrap_or_default()
}

fn save_session(id: &str) {
    let mut sessions = load_sessions();
    if !sessions.iter().any(|s| s == id) {
        sessions.push(id.to_string());
        let _ = std::fs::write(".fake_agy_sessions", sessions.join("\n"));
    }
}

fn perm_request(rpc_id: &str, session_id: &str, tool_name: &str, kind: &str, args: Value) {
    emit(&json!({
        "jsonrpc": "2.0",
        "id": rpc_id,
        "method": "session/request_permission",
        "params": {
            "sessionId": session_id,
            "toolCall": {
                "sessionUpdate": "tool_call",
                "toolCallId": format!("call-{rpc_id}"),
                "name": tool_name,
                "status": "pending",
                "kind": kind,
                "args": args,
                "rawInput": args,
            },
            "options": [
                {"optionId": "allow", "name": "Allow", "kind": "allow_once"},
                {"optionId": "deny", "name": "Deny", "kind": "reject_once"},
            ]
        }
    }));
}

fn wait_for_permission(lines: &mpsc::Receiver<Option<Value>>, expected_rpc_id: &str, session_id: &str) -> Result<String, ()> {
    loop {
        match lines.recv() {
            Ok(Some(msg)) => {
                if msg.get("method").and_then(Value::as_str) == Some("session/cancel")
                    && msg.get("params").and_then(|p| p.get("sessionId")).and_then(Value::as_str) == Some(session_id)
                {
                    return Err(());
                }
                if msg.get("id").and_then(Value::as_str) == Some(expected_rpc_id) {
                    let opt = msg
                        .pointer("/result/outcome/optionId")
                        .and_then(Value::as_str)
                        .unwrap_or("deny")
                        .to_string();
                    return Ok(opt);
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

    // `agy acp --login`: log lines and a link, then it waits for the pasted code. With none it says "login cancelled".
    if args.iter().any(|arg| arg == "--login") {
        let dir = args.iter().position(|arg| arg == "--gemini-dir").and_then(|at| args.get(at + 1)).cloned();
        eprintln!("I1229 11:40:24.707409 1 composite_token_storage.go:261] Using file-based token storage because AGY_CLI_FORCE_FILE_TOKEN_STORAGE is set");
        eprintln!("I1229 11:40:24.735214 1 browser.go:58] consumerOAuth: starting OAuth flow");
        println!("Open this link in a browser to log in with Google:");
        println!("https://accounts.google.com/o/oauth2/auth?access_type=offline&client_id=1071006060591-fake.apps.googleusercontent.com&code_challenge=ZApcKvItY7HqBWAUixTaG5cF_AJgyxHRScnQvZicFB0&code_challenge_method=S256&prompt=consent&redirect_uri=https%3A%2F%2Fexample.invalid%2Fcallback&response_type=code&scope=https%3A%2F%2Fwww.googleapis.com%2Fauth%2Fcloud-platform+https%3A%2F%2Fwww.googleapis.com%2Fauth%2Fuserinfo.email&state=S6jWVeMhN_A");
        println!("Then paste the authorization code, or the full URL of the page you land on, and press Enter:");
        let _ = std::io::stdout().flush();
        let mut code = String::new();
        let _ = std::io::stdin().read_line(&mut code);
        if code.trim().is_empty() {
            eprintln!("login cancelled: no authorization code was entered");
            std::process::exit(1);
        }
        if let Some(dir) = dir {
            let _ = std::fs::create_dir_all(&dir);
            let _ = std::fs::write(std::path::Path::new(&dir).join("oauth_creds.json"), "{\"stand_in\":true}");
        }
        println!("Login successful.");
        return;
    }

    let lines = input();
    let mut session_id = String::new();
    let mut next_perm: u64 = 1;
    let mut next_session: u64 = 1;
    let mut model = "gemini-4-neon-high".to_string();

    while let Ok(Some(msg)) = lines.recv() {
        let method = msg.get("method").and_then(Value::as_str).unwrap_or("");
        let id = msg.get("id").cloned().unwrap_or(Value::Null);
        let params = msg.get("params").cloned().unwrap_or(Value::Null);

        match method {
            "initialize" => {
                note(json!({"event": "initialize", "params": params}));
                respond(
                    &id,
                    json!({
                        "protocolVersion": 1,
                        "agentCapabilities": {
                            "loadSession": true,
                            "mcpCapabilities": {"http": true},
                            "_meta": {"antigravity": {"systemPrompt": {"append": true}}}
                        },
                        "agentInfo": {"name": "Fake Antigravity ACP Server", "version": "1.6.2"},
                        "authMethods": []
                    }),
                );
            }
            "session/new" => {
                let sid = format!("fake-agy-{}", next_session);
                next_session += 1;
                session_id = sid.clone();
                save_session(&sid);
                note(json!({"event": "session/new", "session_id": sid, "params": params}));
                respond(
                    &id,
                    json!({
                        "sessionId": sid,
                        "models": {"currentModelId": model, "availableModels": []}
                    }),
                );
            }
            "session/load" => {
                let requested = params.get("sessionId").and_then(Value::as_str).unwrap_or("").to_string();
                note(json!({"event": "session/load", "params": params}));
                if load_sessions().iter().any(|s| s == &requested) {
                    session_id = requested.clone();
                    // Replay updates like real `agy acp` does during session/load.
                    user_chunk(&session_id, "prior user message");
                    text_chunk(&session_id, "REPLAYED_HISTORY_SHOULD_NOT_APPEAR");
                    respond(&id, json!({"sessionId": session_id, "models": {"currentModelId": model}}));
                } else {
                    error(&id, -32002, &format!("Session not found: {requested}"));
                }
            }
            "session/set_model" => {
                if let Some(m) = params.get("modelId").and_then(Value::as_str) {
                    model = m.to_string();
                }
                note(json!({"event": "session/set_model", "model": model}));
                respond(&id, json!({}));
            }
            "session/prompt" => {
                let text = params
                    .pointer("/prompt/0/text")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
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
                } else if let Some(rest) = text.strip_prefix("safe ") {
                    // Workspace read_file runs without session/request_permission (ADR 0028 gate_limits).
                    text_chunk(&session_id, &format!("safe read {rest} "));
                    respond(&id, json!({"stopReason": "end_turn"}));
                } else if let Some(tool) = text.strip_prefix("ask ") {
                    let rpc_id = format!("jetski-acp-front:{next_perm}");
                    next_perm += 1;
                    let (raw_name, kind, args) = match tool {
                        "Edit" => ("edit_file", "edit", json!({"Path": "f.txt", "Content": "x"})),
                        "Write" => ("write_file", "edit", json!({"Path": "f.txt", "Content": "x"})),
                        "Bash" => ("run_command", "execute", json!({"CommandLine": "echo hi"})),
                        other => (other, "execute", json!({})),
                    };
                    perm_request(&rpc_id, &session_id, raw_name, kind, args);
                    match wait_for_permission(&lines, &rpc_id, &session_id) {
                        Ok(opt) if opt == "allow" => {
                            text_chunk(&session_id, &format!("{tool} allow "));
                            respond(&id, json!({"stopReason": "end_turn"}));
                        }
                        Ok(opt) => {
                            text_chunk(&session_id, &format!("{tool} {opt} "));
                            respond(&id, json!({"stopReason": "end_turn"}));
                        }
                        Err(()) => {
                            respond(&id, json!({"stopReason": "cancelled"}));
                        }
                    }
                } else if let Some(rest) = text.strip_prefix("mcp ") {
                    let mut parts = rest.splitn(2, ' ');
                    let server = parts.next().unwrap_or("");
                    let tool_name = parts.next().unwrap_or("");
                    let rpc_id = format!("jetski-acp-front:{next_perm}");
                    next_perm += 1;
                    perm_request(
                        &rpc_id,
                        &session_id,
                        "call_mcp_tool",
                        "execute",
                        json!({"ServerName": server, "ToolName": tool_name, "Arguments": {}}),
                    );
                    match wait_for_permission(&lines, &rpc_id, &session_id) {
                        Ok(opt) => {
                            text_chunk(&session_id, &format!("mcp {server}/{tool_name} {opt} "));
                            respond(&id, json!({"stopReason": "end_turn"}));
                        }
                        Err(()) => respond(&id, json!({"stopReason": "cancelled"})),
                    }
                } else if text == "two-asks" {
                    let r1 = format!("jetski-acp-front:{next_perm}");
                    next_perm += 1;
                    let r2 = format!("jetski-acp-front:{next_perm}");
                    next_perm += 1;
                    perm_request(&r1, &session_id, "write_file", "edit", json!({"Path": "a.txt"}));
                    perm_request(&r2, &session_id, "run_command", "execute", json!({"CommandLine": "echo two"}));
                    let mut got = std::collections::HashMap::new();
                    while got.len() < 2 {
                        match lines.recv() {
                            Ok(Some(m)) => {
                                if let Some(rid) = m.get("id").and_then(Value::as_str) {
                                    if rid == r1 || rid == r2 {
                                        let opt = m.pointer("/result/outcome/optionId").and_then(Value::as_str).unwrap_or("deny").to_string();
                                        got.insert(rid.to_string(), opt);
                                    }
                                }
                            }
                            _ => break,
                        }
                    }
                    text_chunk(&session_id, &format!("first={} second={} ", got.get(&r1).map(String::as_str).unwrap_or("none"), got.get(&r2).map(String::as_str).unwrap_or("none")));
                    respond(&id, json!({"stopReason": "end_turn"}));
                } else if text == "wait-cancel" {
                    let rpc_id = format!("jetski-acp-front:{next_perm}");
                    next_perm += 1;
                    perm_request(&rpc_id, &session_id, "run_command", "execute", json!({"CommandLine": "Start-Sleep 30"}));
                    match wait_for_permission(&lines, &rpc_id, &session_id) {
                        Ok(opt) => {
                            text_chunk(&session_id, &format!("unexpected {opt}"));
                            respond(&id, json!({"stopReason": "end_turn"}));
                        }
                        Err(()) => {
                            respond(&id, json!({"stopReason": "cancelled"}));
                        }
                    }
                } else {
                    text_chunk(&session_id, &format!("echo:{text}"));
                    respond(&id, json!({"stopReason": "end_turn"}));
                }
            }
            "session/cancel" => {
                note(json!({"event": "session/cancel"}));
            }
            _ => {
                if !id.is_null() {
                    error(&id, -32601, "Method not found");
                }
            }
        }
    }
}
