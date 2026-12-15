//! A stand-in for `codex app-server`, for the Codex backend's tests (ADR 0020).
//!
//! It speaks the messages the real codex-cli 0.154.0 sent when work order 8245b799 and the probes of work order dab32c88
//! measured it: `initialize` then `initialized`, `model/list`, `thread/start` and `thread/resume`, `turn/start` answered with
//! the turn and followed by `turn/started`, `item/agentMessage/delta`, `turn/completed`, and approvals put to the client as
//! server requests. What a turn does is chosen by the first word of the user's message, so that a test reads as a story.
//!
//! This is a test double, not a claim about Codex: `tests/codex_real.rs` is what runs the real one.
//!
//! It writes down what it was given in `received.jsonl` in its working folder: its arguments, the names (not values) of its
//! environment, and the parameters of each `thread/start`, `thread/resume` and `turn/start`.

use std::io::{BufRead, Write};
use std::sync::mpsc;
use std::time::Duration;

use serde_json::{json, Value};

fn emit(line: &Value) {
    let out = std::io::stdout();
    let mut out = out.lock();
    let _ = writeln!(out, "{line}");
    let _ = out.flush();
}

fn emit_raw(text: &str) {
    let out = std::io::stdout();
    let mut out = out.lock();
    let _ = writeln!(out, "{text}");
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

fn refuse(id: &Value, message: &str) {
    emit(&json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32600, "message": message}}));
}

fn notify(method: &str, params: Value) {
    emit(&json!({"jsonrpc": "2.0", "method": method, "params": params}));
}

/// The id of a request this server makes: a number, or text when a test asks for it (the real server's ids are either).
fn rid(n: u64) -> Value {
    if flag("string-ids") {
        json!(format!("srv-{n}"))
    } else {
        json!(n)
    }
}

fn request(id: u64, method: &str, params: Value) {
    emit(&json!({"jsonrpc": "2.0", "id": rid(id), "method": method, "params": params}));
}

fn sleep_forever() -> ! {
    loop {
        std::thread::sleep(Duration::from_secs(3600));
    }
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

/// A behaviour a test switches on by a line in `fake_codex.flags` in the working folder (the backend gives the program no
/// arguments of its own to carry it).
fn flag(name: &str) -> bool {
    std::fs::read_to_string("fake_codex.flags").map(|t| t.lines().any(|l| l.trim() == name)).unwrap_or(false)
}

fn thread_ids() -> Vec<String> {
    std::fs::read_to_string(".fake_codex_threads").map(|t| t.lines().map(str::to_string).collect()).unwrap_or_default()
}

struct Server {
    /// `initialize` was answered, and `initialized` was received: until both, the server refuses every other request, as the
    /// protocol says a server does (a stand-in rule from the protocol's description, not something observed from the real one).
    initialize_seen: bool,
    initialized: bool,
    lines: mpsc::Receiver<Option<Value>>,
    model: String,
    next_thread: u64,
    next_turn: u64,
    next_request: u64,
}

impl Server {
    fn next(&self) -> Option<Value> {
        self.lines.recv().ok().flatten()
    }

    fn turn_object(&self, id: &str, status: &str) -> Value {
        json!({"id": id, "items": [], "status": status})
    }

    fn run(&mut self) {
        while let Some(message) = self.next() {
            let method = message.get("method").and_then(Value::as_str).unwrap_or("").to_string();
            let id = message.get("id").cloned().unwrap_or(Value::Null);
            let params = message.get("params").cloned().unwrap_or(Value::Null);
            if method != "initialize" && method != "initialized" && !id.is_null() && !(self.initialize_seen && self.initialized) {
                refuse(&id, "Not initialized");
                continue;
            }
            match method.as_str() {
                "initialize" => {
                    if flag("hang-at-start") {
                        sleep_forever();
                    }
                    if flag("huge-initialize") {
                        let out = std::io::stdout();
                        let mut out = out.lock();
                        let _ = out.write_all(&vec![b'x'; 17_000_000]);
                        let _ = out.write_all(b"\n");
                        let _ = out.flush();
                        continue;
                    }
                    self.initialize_seen = true;
                    respond(&id, json!({"userAgent": "fake-codex/0.154.0", "codexHome": "C:\\fake", "platformFamily": "windows", "platformOs": "windows"}));
                }
                "initialized" => self.initialized = self.initialize_seen,
                "model/list" => {
                    let models = flag("no-models");
                    respond(&id, json!({"data": if models { json!([]) } else { json!([
                        {"id": "hidden-one", "model": "hidden-one", "hidden": true, "isDefault": false},
                        {"id": "plain-one", "model": "plain-one", "hidden": false, "isDefault": false},
                        {"id": "fake-default", "model": "fake-default", "hidden": false, "isDefault": true}
                    ]) }, "nextCursor": null}));
                }
                "thread/start" => {
                    note(json!({"thread/start": params}));
                    self.model = params.get("model").and_then(Value::as_str).unwrap_or("").to_string();
                    self.next_thread += 1;
                    let thread = format!("fake-thread-{}-{}", std::process::id(), self.next_thread);
                    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(".fake_codex_threads") {
                        let _ = writeln!(f, "{thread}");
                    }
                    if flag("stray-response") {
                        // an answer to a request nobody made, with a thread of its own: it is not the answer being waited for
                        respond(&json!(9999), json!({"thread": {"id": "stray-thread", "status": {"type": "idle"}}}));
                    }
                    if flag("early-text") {
                        notify("item/agentMessage/delta", json!({"threadId": thread, "turnId": "t0", "itemId": "i0", "delta": "early words "}));
                    }
                    if flag("no-thread-id") {
                        respond(&id, json!({"thread": {"status": {"type": "idle"}}}));
                        continue;
                    }
                    respond(&id, json!({"thread": {"id": thread, "status": {"type": "idle"}}, "model": self.model, "approvalPolicy": params["approvalPolicy"], "cwd": params["cwd"]}));
                }
                "thread/resume" => {
                    note(json!({"thread/resume": params}));
                    let wanted = params.get("threadId").and_then(Value::as_str).unwrap_or("");
                    if thread_ids().iter().any(|t| t == wanted) {
                        self.model = params.get("model").and_then(Value::as_str).unwrap_or("").to_string();
                        respond(&id, json!({"thread": {"id": wanted, "status": {"type": "idle"}}}));
                    } else {
                        refuse(&id, &format!("no rollout found for thread id {wanted}"));
                    }
                }
                "turn/start" => {
                    note(json!({"turn/start": params}));
                    if flag("refuse-turns") {
                        refuse(&id, "the thread is busy with another turn");
                        continue;
                    }
                    if flag("refuse-turns-key") {
                        refuse(&id, "the key sk-ant-api03-abcdefghijklmnopqrstuvwx was refused");
                        continue;
                    }
                    if flag("slow-turn-start") {
                        // the client has no id for the turn for a while: what it does with an interrupt asked for meanwhile
                        std::thread::sleep(Duration::from_millis(400));
                    }
                    let text = params.pointer("/input/0/text").and_then(Value::as_str).unwrap_or("").to_string();
                    self.turn(&id, params.get("threadId").and_then(Value::as_str).unwrap_or(""), &text);
                }
                "turn/interrupt" => respond(&id, json!({})),
                _ => {
                    if !id.is_null() {
                        refuse(&id, &format!("the stand-in does not handle {method}"));
                    }
                }
            }
        }
    }

    fn words(&self, thread: &str, turn: &str, text: &str) {
        for word in text.split_whitespace() {
            notify("item/agentMessage/delta", json!({"threadId": thread, "turnId": turn, "itemId": "item-1", "delta": format!("{word} ")}));
        }
    }

    fn finish(&self, thread: &str, turn: &str, status: &str, error: Option<&str>) {
        let mut object = self.turn_object(turn, status);
        if let Some(message) = error {
            object["error"] = json!({"message": message});
        }
        notify("turn/completed", json!({"threadId": thread, "turn": object}));
    }

    /// Waits for the answer to the request this server made, and says what the client answered. `None`: the client went away,
    /// or interrupted the turn while the request waited, which the real server (codex-cli 0.154.0, observed by work order
    /// 8d77de87) answers in this order: the interrupt's result, then `turn/completed` with the status `interrupted`, and only
    /// then `serverRequest/resolved` for the request that was waiting.
    fn answer_to(&mut self, request_id: u64, thread: &str, turn: &str) -> Option<Value> {
        loop {
            let message = self.next()?;
            if message.get("id") == Some(&rid(request_id)) && message.get("method").is_none() {
                return Some(message);
            }
            if message.get("method").and_then(Value::as_str) == Some("turn/interrupt") {
                respond(&message["id"], json!({}));
                self.finish(thread, turn, "interrupted", None);
                notify("serverRequest/resolved", json!({"threadId": thread, "requestId": rid(request_id)}));
                return None;
            }
        }
    }

    fn turn(&mut self, id: &Value, thread: &str, text: &str) {
        self.next_turn += 1;
        let turn = format!("turn-{}", self.next_turn);
        respond(id, json!({"turn": self.turn_object(&turn, "inProgress")}));
        notify("turn/started", json!({"threadId": thread, "turn": self.turn_object(&turn, "inProgress")}));
        let mut parts = text.splitn(2, ' ');
        let verb = parts.next().unwrap_or("");
        let rest = parts.next().unwrap_or("");
        if self.model == "refused-model" {
            self.finish(thread, &turn, "failed", Some("model_not_found: not supported when using Codex with a ChatGPT account"));
            return;
        }
        match verb {
            "say" => {
                self.words(thread, &turn, rest);
                self.finish(thread, &turn, "completed", None);
            }
            "safe" => {
                // a command the server judges safe itself (what the ADR says of reading a file or a folder; the real server, on Windows, judged none of
                // seven commands safe and asked about each, so this is a possibility the stand-in keeps, not an observation): it runs and the client is told, and nothing is asked
                let item = |status: &str| json!({"type": "commandExecution", "id": "item-2", "command": rest, "cwd": "C:\\fake", "status": status, "commandActions": []});
                notify("item/started", json!({"threadId": thread, "turnId": turn, "item": item("inProgress")}));
                notify("item/completed", json!({"threadId": thread, "turnId": turn, "item": item("completed")}));
                self.words(thread, &turn, &format!("safe ran {rest}"));
                self.finish(thread, &turn, "completed", None);
            }
            "runs" => {
                // a command (or, with `edit`, a file change) as the real server (codex-cli 0.154.0, work order 76d12400) puts it: the
                // item starts, the owner is asked, and after an accept the item ends (`ends`, or `failed`: it ended with the status
                // failed) or, when the shell cannot be started, never does (`hangs`); a decline ends the item `declined`, unless the
                // story is `quiet`, which ends no item at all. `twice` does it for a second item after the first is answered.
                let words: Vec<&str> = rest.split_whitespace().collect();
                let how = words.first().copied().unwrap_or("ends");
                let edit = words.contains(&"edit");
                let (kind, method) = if edit { ("fileChange", "item/fileChange/requestApproval") } else { ("commandExecution", "item/commandExecution/requestApproval") };
                let mut decisions = Vec::new();
                for n in 1..=(if words.contains(&"twice") { 2 } else { 1 }) {
                    let id = format!("{turn}-item-{n}"); // the real server's item ids are new for every item, so one turn's are never another's
                    let item = |status: &str| json!({"type": kind, "id": id, "command": "ls", "cwd": "C:\\fake", "status": status, "commandActions": []});
                    notify("item/started", json!({"threadId": thread, "turnId": turn, "item": item("inProgress")}));
                    self.next_request += 1;
                    let request_id = 100 + self.next_request;
                    request(request_id, method, json!({"kind": "command", "itemId": id, "threadId": thread, "turnId": turn, "startedAtMs": 1, "command": "ls", "cwd": "C:\\fake", "commandActions": [{"type": "unknown", "command": "ls"}]}));
                    let Some(answer) = self.answer_to(request_id, thread, &turn) else { return };
                    let decision = answer.pointer("/result/decision").and_then(Value::as_str).unwrap_or("none").to_string();
                    notify("serverRequest/resolved", json!({"threadId": thread, "requestId": rid(request_id)}));
                    match (how, decision.as_str()) {
                        ("quiet", _) => {}
                        (_, "accept") if how == "hangs" => {}
                        (_, "accept") => notify("item/completed", json!({"threadId": thread, "turnId": turn, "item": item(if how == "failed" { "failed" } else { "completed" })})),
                        _ => notify("item/completed", json!({"threadId": thread, "turnId": turn, "item": item("declined")})),
                    }
                    decisions.push(decision);
                }
                self.words(thread, &turn, &format!("runs {}", decisions.join(" ")));
                self.finish(thread, &turn, "completed", None);
            }
            "fail" => self.finish(thread, &turn, "failed", Some(rest)),
            "reject" => {
                // the server refuses nothing here: it answers a turn with an error the client must not wait on
                notify("error", json!({"threadId": thread, "turnId": turn, "willRetry": false, "error": {"message": rest}}));
                self.finish(thread, &turn, "failed", Some(rest));
            }
            "ask" | "askthen" => {
                let what = rest.split_whitespace().next().unwrap_or("Bash");
                self.next_request += 1;
                let request_id = 100 + self.next_request;
                let (method, params) = match what {
                    "Edit" => ("item/fileChange/requestApproval", json!({"itemId": "item-2", "threadId": thread, "turnId": turn, "startedAtMs": 1, "reason": null})),
                    "Perm" => ("item/permissions/requestApproval", json!({"itemId": "item-2", "threadId": thread, "turnId": turn, "startedAtMs": 1, "cwd": "C:\\fake", "permissions": {"network": {"enabled": true}}})),
                    "Input" => ("item/tool/requestUserInput", json!({"itemId": "item-2", "threadId": thread, "turnId": turn, "questions": []})),
                    "Elicit" => ("mcpServer/elicitation/request", json!({"threadId": thread, "serverName": "x", "message": "m"})),
                    "Legacy" => ("execCommandApproval", json!({"conversationId": thread, "callId": "c", "command": ["ls"], "cwd": "C:\\fake", "parsedCmd": []})),
                    "Unknown" => ("something/new", json!({})),
                    // the shape the real server sent (a decline is not among its `availableDecisions`, and it takes one all the same)
                    _ => (
                        "item/commandExecution/requestApproval",
                        json!({"kind": "command", "itemId": "item-2", "threadId": thread, "turnId": turn, "startedAtMs": 1, "environmentId": "local", "command": "ls", "cwd": "C:\\fake", "commandActions": [{"type": "unknown", "command": "ls"}], "proposedExecpolicyAmendment": ["ls"], "availableDecisions": ["accept", {"acceptWithExecpolicyAmendment": {"execpolicy_amendment": ["ls"]}}, "cancel"]}),
                    ),
                };
                request(request_id, method, params);
                let Some(answer) = self.answer_to(request_id, thread, &turn) else { return };
                note(json!({"answer": answer.get("result").cloned().unwrap_or(Value::Null), "error": answer.get("error").cloned().unwrap_or(Value::Null), "to": method}));
                let decision = answer.pointer("/result/decision").and_then(Value::as_str).unwrap_or("none").to_string();
                self.words(thread, &turn, &format!("{what} {decision}"));
                if verb == "askthen" {
                    // a second request in the same turn
                    self.next_request += 1;
                    let second = 100 + self.next_request;
                    request(second, "item/commandExecution/requestApproval", json!({"itemId": "item-3", "threadId": thread, "turnId": turn, "startedAtMs": 2, "command": "pwd", "cwd": "C:\\fake"}));
                    let Some(answer) = self.answer_to(second, thread, &turn) else { return };
                    let decision = answer.pointer("/result/decision").and_then(Value::as_str).unwrap_or("none").to_string();
                    self.words(thread, &turn, &format!("second {decision}"));
                }
                self.finish(thread, &turn, "completed", None);
            }
            "twoask" => {
                // two requests put at once: the second waits behind the first in the supervisor's log
                self.next_request += 2;
                let (a, b) = (100 + self.next_request - 1, 100 + self.next_request);
                request(a, "item/commandExecution/requestApproval", json!({"itemId": "i1", "threadId": thread, "turnId": turn, "startedAtMs": 1, "command": "ls", "cwd": "C:\\fake"}));
                request(b, "item/fileChange/requestApproval", json!({"itemId": "i2", "threadId": thread, "turnId": turn, "startedAtMs": 1}));
                let mut said = Vec::new();
                for want in [a, b] {
                    let Some(answer) = self.answer_to(want, thread, &turn) else { return };
                    said.push(answer.pointer("/result/decision").and_then(Value::as_str).unwrap_or("none").to_string());
                }
                self.words(thread, &turn, &format!("first {} second {}", said[0], said[1]));
                self.finish(thread, &turn, "completed", None);
            }
            "withdraw" => {
                self.next_request += 1;
                let request_id = 100 + self.next_request;
                request(request_id, "item/commandExecution/requestApproval", json!({"itemId": "i1", "threadId": thread, "turnId": turn, "startedAtMs": 1, "command": "ls", "cwd": "C:\\fake"}));
                std::thread::sleep(Duration::from_millis(300));
                notify("serverRequest/resolved", json!({"threadId": thread, "requestId": rid(request_id)}));
                self.words(thread, &turn, "went on");
                self.finish(thread, &turn, "completed", None);
            }
            "abandon" => {
                // a request nobody answers, and a turn that ends anyway
                self.next_request += 1;
                let request_id = 100 + self.next_request;
                request(request_id, "item/commandExecution/requestApproval", json!({"itemId": "i1", "threadId": thread, "turnId": turn, "startedAtMs": 1, "command": "ls", "cwd": "C:\\fake"}));
                std::thread::sleep(Duration::from_millis(200));
                self.words(thread, &turn, "gave up waiting");
                self.finish(thread, &turn, "completed", None);
            }
            "threeask" | "threewithdraw" => {
                // three requests at once; the second is taken back while it waits, when asked
                self.next_request += 3;
                let ids = [100 + self.next_request - 2, 100 + self.next_request - 1, 100 + self.next_request];
                let methods = ["item/commandExecution/requestApproval", "item/fileChange/requestApproval", "item/commandExecution/requestApproval"];
                for (n, m) in ids.iter().zip(methods) {
                    request(*n, m, json!({"itemId": format!("i{n}"), "threadId": thread, "turnId": turn, "startedAtMs": 1, "command": "ls", "cwd": "C:\\fake"}));
                }
                if verb == "threewithdraw" {
                    std::thread::sleep(Duration::from_millis(300));
                    notify("serverRequest/resolved", json!({"threadId": thread, "requestId": rid(ids[1])}));
                }
                let mut said = Vec::new();
                for (k, want) in ids.iter().enumerate() {
                    if verb == "threewithdraw" && k == 1 {
                        continue;
                    }
                    let Some(answer) = self.answer_to(*want, thread, &turn) else { return };
                    said.push(answer.pointer("/result/decision").and_then(Value::as_str).unwrap_or("none").to_string());
                }
                self.words(thread, &turn, &said.join(" and "));
                self.finish(thread, &turn, "completed", None);
            }
            "askfail" => {
                // a request this host does not handle, and then a turn that fails with its own reason
                self.next_request += 1;
                let request_id = 100 + self.next_request;
                request(request_id, "item/permissions/requestApproval", json!({"itemId": "i", "threadId": thread, "turnId": turn, "startedAtMs": 1, "cwd": "C:\\fake", "permissions": {}}));
                let Some(_) = self.answer_to(request_id, thread, &turn) else { return };
                self.finish(thread, &turn, "failed", Some(rest));
            }
            "noisy" => {
                // a great deal on stderr, the last line the one that says why, and then the end
                for n in 0..4000 {
                    eprintln!("noise line {n} {}", "x".repeat(40));
                }
                eprintln!("the reason is at the end");
                std::process::exit(4);
            }
            "nonl" => {
                // the last words, with no line end, and then the end of the process
                let out = std::io::stdout();
                let mut out = out.lock();
                let line = json!({"jsonrpc": "2.0", "method": "item/agentMessage/delta", "params": {"threadId": thread, "turnId": turn, "itemId": "i", "delta": "unfinished line"}});
                let _ = write!(out, "{line}");
                let _ = out.flush();
                std::process::exit(0);
            }
            "sayhuge" => {
                // some words, and then a line no message is the size of
                self.words(thread, &turn, "before the huge line");
                let out = std::io::stdout();
                let mut out = out.lock();
                let _ = out.write_all(&vec![b'x'; 17_000_000]);
                let _ = out.write_all(b"\n");
                let _ = out.flush();
            }
            "hangwords" => {
                // three words, the last two of which a batching reader holds for a moment, and then the turn waits
                self.words(thread, &turn, "one two three");
                loop {
                    let Some(message) = self.next() else { return };
                    if message.get("method").and_then(Value::as_str) == Some("turn/interrupt") {
                        respond(&message["id"], json!({}));
                        self.finish(thread, &turn, "interrupted", None);
                        return;
                    }
                }
            }
            "saydie" => {
                self.words(thread, &turn, "last words before dying");
                eprintln!("fake codex: dying after speaking");
                std::process::exit(5);
            }
            "withdraw2" => {
                // two requests at once, and the server takes the first back: the second is then the one the owner is asked
                self.next_request += 2;
                let (a, b) = (100 + self.next_request - 1, 100 + self.next_request);
                request(a, "item/commandExecution/requestApproval", json!({"itemId": "i1", "threadId": thread, "turnId": turn, "startedAtMs": 1, "command": "ls", "cwd": "C:\\fake"}));
                request(b, "item/fileChange/requestApproval", json!({"itemId": "i2", "threadId": thread, "turnId": turn, "startedAtMs": 1}));
                std::thread::sleep(Duration::from_millis(300));
                notify("serverRequest/resolved", json!({"threadId": thread, "requestId": rid(a)}));
                let Some(answer) = self.answer_to(b, thread, &turn) else { return };
                let decision = answer.pointer("/result/decision").and_then(Value::as_str).unwrap_or("none").to_string();
                self.words(thread, &turn, &format!("second {decision}"));
                self.finish(thread, &turn, "completed", None);
            }
            "huge" => {
                // one line of the size asked for, which no message is
                let n: usize = rest.split_whitespace().next().and_then(|s| s.parse().ok()).unwrap_or(1000);
                let out = std::io::stdout();
                let mut out = out.lock();
                let chunk = vec![b'x'; 1024 * 1024];
                let mut left = n;
                while left > 0 {
                    let k = left.min(chunk.len());
                    let _ = out.write_all(&chunk[..k]);
                    left -= k;
                }
                let _ = out.write_all(b"\n");
                let _ = out.flush();
            }
            "hang" => {
                self.words(thread, &turn, "working");
                loop {
                    let Some(message) = self.next() else { return };
                    if message.get("method").and_then(Value::as_str) == Some("turn/interrupt") {
                        note(json!({"turn/interrupt": message["params"]}));
                        respond(&message["id"], json!({}));
                        self.finish(thread, &turn, "interrupted", None);
                        return;
                    }
                }
            }
            "stuck" => {
                // never answers and never ends the turn; reads nothing more: the pipe fills
                self.words(thread, &turn, "stuck");
                sleep_forever();
            }
            "pid" => {
                self.words(thread, &turn, &format!("pid={}", std::process::id()));
                self.finish(thread, &turn, "completed", None);
            }
            "junk" => {
                emit_raw("this line is not JSON at all");
                emit_raw("[1, 2, 3]");
                self.words(thread, &turn, "after junk");
                self.finish(thread, &turn, "completed", None);
            }
            "die" => {
                eprintln!("fake codex: dying on purpose: {rest}");
                std::process::exit(3);
            }
            "child" => {
                // starts a process of its own that outlives a polite end, and says its id
                let child = std::process::Command::new(std::env::current_exe().unwrap()).arg("--sleep").spawn().expect("a child");
                self.words(thread, &turn, &format!("child={}", child.id()));
                self.finish(thread, &turn, "completed", None);
                std::mem::forget(child);
            }
            other => {
                self.words(thread, &turn, &format!("unknown verb {other}"));
                self.finish(thread, &turn, "completed", None);
            }
        }
    }
}

fn main() {
    if std::env::args().any(|a| a == "--sleep") {
        sleep_forever();
    }
    // the first thing written down is what this process was started with
    note(json!({"argv": std::env::args().skip(1).collect::<Vec<_>>(), "env": std::env::vars().map(|(k, _)| k).collect::<Vec<_>>(), "pid": std::process::id()}));
    if flag("exit-at-start") {
        eprintln!("fake codex: cannot start");
        std::process::exit(2);
    }
    let mut server = Server { initialize_seen: false, initialized: false, lines: input(), model: String::new(), next_thread: 0, next_turn: 0, next_request: 0 };
    server.run();
}
