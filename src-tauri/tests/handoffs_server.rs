// The loopback server the hand-off tools are reached through (ADR 0022). Everything here is a real socket: raw HTTP is
// written and read, so what a browser or the CLI could send is what is tested.

mod support;

use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use dream_command_lib::agents::{Agent, AgentStore, NewAgent};
use dream_command_lib::handoffs::mcp::MAX_BODY;
use dream_command_lib::handoffs::server::{HandoffServer, Tokens, TOKEN_ENV};
use dream_command_lib::handoffs::tools::{HandoffTools, Notifier, Roster};
use dream_command_lib::handoffs::{Handoff, HandoffStore};
use serde_json::{json, Value};
use support::Dir;

struct AgentsRoster(Mutex<AgentStore>);

impl Roster for AgentsRoster {
    fn get(&self, id: &str) -> Option<Agent> {
        self.0.lock().unwrap().get(id).unwrap()
    }
    fn by_name(&self, project: &str, name: &str) -> Option<Agent> {
        self.0.lock().unwrap().list(project).unwrap().into_iter().find(|a| a.name == name)
    }
    fn subordinates(&self, id: &str) -> Vec<Agent> {
        let store = self.0.lock().unwrap();
        let Some(me) = store.get(id).unwrap() else { return vec![] };
        store.list(&me.project).unwrap().into_iter().filter(|a| a.orchestrator_id.as_deref() == Some(id)).collect()
    }
}

#[derive(Default)]
struct Told(Mutex<Vec<String>>);

impl Notifier for Told {
    fn handoff_sent(&self, h: &Handoff) {
        self.0.lock().unwrap().push(format!("sent {} {}", h.sender_id, h.target_id));
    }
    fn handoff_replied(&self, h: &Handoff) {
        self.0.lock().unwrap().push(format!("replied {}", h.id));
    }
}

struct Rig {
    _dir: Dir,
    server: HandoffServer,
    tokens: Arc<Tokens>,
    told: Arc<Told>,
    store_path: std::path::PathBuf,
    boss: Agent,
    writer: Agent,
}

fn rig_with_timeout(timeout: Duration) -> Rig {
    let dir = Dir::new();
    let mut agents = AgentStore::open(&dir.path().join("agents.db")).unwrap();
    let mut make = |name: &str, boss: Option<&Agent>| {
        let a = agents.create(&NewAgent { project: "C:/work/app".to_string(), name: name.to_string(), backend: "claude".to_string(), model: None, role: String::new(), profile: None }).unwrap();
        match boss {
            Some(b) => agents.set_orchestrator(&a.id, Some(&b.id)).unwrap(),
            None => a,
        }
    };
    let boss = make("boss", None);
    let writer = make("writer", Some(&boss));
    let store_path = dir.path().join("handoffs.db");
    let told = Arc::new(Told::default());
    let tools = Arc::new(HandoffTools::new(Arc::new(Mutex::new(HandoffStore::open(&store_path).unwrap())), Arc::new(AgentsRoster(Mutex::new(agents))), told.clone()));
    let tokens = Arc::new(Tokens::new());
    let server = HandoffServer::start_with_timeout(tools, tokens.clone(), timeout).unwrap();
    Rig { _dir: dir, server, tokens, told, store_path, boss, writer }
}

fn rig() -> Rig {
    rig_with_timeout(Duration::from_secs(5))
}

/// Sends `raw` and reads the whole answer: (status code, headers lowercased, body).
fn exchange(rig: &Rig, raw: &[u8]) -> (u16, String, String) {
    let mut s = TcpStream::connect(rig.server.addr()).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
    let _ = s.write_all(raw);
    let mut out = Vec::new();
    let _ = s.read_to_end(&mut out);
    let text = String::from_utf8_lossy(&out).to_string();
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    let code = head.split(' ').nth(1).and_then(|c| c.parse().ok()).unwrap_or(0);
    (code, head.to_ascii_lowercase(), body.to_string())
}

fn post(rig: &Rig, token: Option<&str>, extra: &str, body: &str) -> (u16, String, String) {
    let auth = token.map(|t| format!("Authorization: Bearer {t}\r\n")).unwrap_or_default();
    let raw = format!("POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{auth}{extra}\r\n{body}", rig.server.port(), body.len());
    exchange(rig, raw.as_bytes())
}

fn call(rig: &Rig, token: &str, tool: &str, args: Value) -> Value {
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": tool, "arguments": args}}).to_string();
    let (code, _, text) = post(rig, Some(token), "", &body);
    assert_eq!(code, 200, "{text}");
    serde_json::from_str::<Value>(&text).unwrap()["result"].clone()
}

#[test]
fn it_serves_the_loopback_address_only_and_names_its_url_and_the_variable_the_token_travels_in() {
    let rig = rig();
    assert!(rig.server.addr().ip().is_loopback() && rig.server.addr().ip().to_string() == "127.0.0.1", "{}", rig.server.addr());
    assert_ne!(rig.server.port(), 0);
    assert_eq!(rig.server.url(), format!("http://127.0.0.1:{}/mcp", rig.server.port()));
    assert_eq!(TOKEN_ENV, "DREAM_COMMAND_HANDOFF_TOKEN");
}

#[test]
fn the_token_names_the_agent_so_the_same_call_does_what_the_session_it_came_from_may_do() {
    let rig = rig();
    let boss = rig.tokens.mint("s-boss", &rig.boss.id).unwrap();
    let writer = rig.tokens.mint("s-writer", &rig.writer.id).unwrap();
    assert_ne!(boss, writer);
    assert!(boss.len() == 64 && boss.bytes().all(|b| b.is_ascii_hexdigit()), "256 bits in hex: {boss}");

    // the call the boss's session makes is a hand-off from the boss; the same call from the writer's session is refused
    let r = call(&rig, &boss, "send_task", json!({"agent": "writer", "text": "write it"}));
    assert_eq!(r["isError"], false, "{r}");
    assert_eq!(rig.told.0.lock().unwrap().clone(), vec![format!("sent {} {}", rig.boss.id, rig.writer.id)]);
    let r = call(&rig, &writer, "send_task", json!({"agent": "boss", "text": "write it"}));
    assert_eq!(r["isError"], true, "{r}");
    assert!(r["content"][0]["text"].as_str().unwrap().contains("does not answer to"));

    // the initialize and the list a real CLI asks first are served over the wire, and a notification is accepted with no body
    let (code, head, body) = post(&rig, Some(&boss), "", r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}"#);
    assert_eq!(code, 200);
    assert!(head.contains("content-type: application/json") && head.contains("connection: close") && head.contains("cache-control: no-store"), "{head}");
    assert_eq!(serde_json::from_str::<Value>(&body).unwrap()["result"]["serverInfo"]["name"], "dream-command");
    let (code, _, body) = post(&rig, Some(&boss), "", r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#);
    assert_eq!((code, body.as_str()), (202, ""));
}

#[test]
fn a_token_is_one_session_s_and_stops_working_when_the_session_ends_or_a_new_one_is_made() {
    let rig = rig();
    let first = rig.tokens.mint("s1", &rig.boss.id).unwrap();
    let ping = r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#;
    assert_eq!(post(&rig, Some(&first), "", ping).0, 200);
    // the same session minting again replaces its token: the old one is dead, the new one works
    let second = rig.tokens.mint("s1", &rig.boss.id).unwrap();
    assert_ne!(first, second);
    assert_eq!(rig.tokens.len(), 1);
    assert_eq!(post(&rig, Some(&first), "", ping).0, 401);
    assert_eq!(post(&rig, Some(&second), "", ping).0, 200);
    // another session's token is untouched by that session ending
    let other = rig.tokens.mint("s2", &rig.writer.id).unwrap();
    rig.tokens.revoke("s1");
    assert_eq!(post(&rig, Some(&second), "", ping).0, 401);
    assert_eq!(post(&rig, Some(&other), "", ping).0, 200);
    assert_eq!(rig.tokens.agent_for(&other), Some(rig.writer.id.clone()));
    assert_eq!(rig.tokens.agent_for(&second), None);
    // a token is not printed with the registry that holds it
    assert_eq!(format!("{:?}", rig.tokens), "Tokens(1 held)");
    assert!(!format!("{:?}", rig.tokens).contains(&other));
}

#[test]
fn a_request_without_a_known_token_a_browser_or_a_rebinding_page_is_refused_before_anything_runs() {
    let rig = rig();
    let token = rig.tokens.mint("s1", &rig.boss.id).unwrap();
    let ping = r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#;
    let port = rig.server.port();

    // no token, a token that was never minted, another scheme, an empty bearer, and a token of the right length that is wrong
    let wrong = "0".repeat(64);
    for (auth, why) in [(None, "none"), (Some(wrong.as_str()), "wrong"), (Some(""), "empty")] {
        let (code, head, _) = post(&rig, auth, "", ping);
        assert_eq!(code, 401, "{why}");
        assert!(head.contains("www-authenticate: bearer"), "{head}");
    }
    let (code, _, _) = post(&rig, None, &format!("Authorization: Basic {token}\r\n"), ping);
    assert_eq!(code, 401, "the token under another scheme is not accepted");
    assert!(rig.told.0.lock().unwrap().is_empty());

    // Host: only the loopback name with this port; Origin: never (a page in a browser sends one)
    for (host, why) in [("evil.example", "another name"), ("127.0.0.1", "no port"), (&format!("127.0.0.1:{}", port + 1) as &str, "another port"), (&format!("evil.example:{port}") as &str, "a rebound name")] {
        let raw = format!("POST /mcp HTTP/1.1\r\nHost: {host}\r\nAuthorization: Bearer {token}\r\nContent-Length: {}\r\n\r\n{ping}", ping.len());
        assert_eq!(exchange(&rig, raw.as_bytes()).0, 403, "{why}");
    }
    assert_eq!(post(&rig, Some(&token), "Origin: http://evil.example\r\n", ping).0, 403, "a request that names an origin is a page's");
    let (code, _, _) = post(&rig, Some(&token), &format!("Host: 127.0.0.1:{port}\r\n"), ping);
    assert_eq!(code, 403, "two Host headers are refused");
    let raw = format!("POST /mcp HTTP/1.1\r\nHost: localhost:{port}\r\nAuthorization: Bearer {token}\r\nContent-Length: {}\r\n\r\n{ping}", ping.len());
    assert_eq!(exchange(&rig, raw.as_bytes()).0, 200, "localhost with this port is this machine too");

    // only POST on the one path: a preflight gets no permission headers
    let (code, head, _) = exchange(&rig, format!("OPTIONS /mcp HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: http://evil.example\r\nAccess-Control-Request-Method: POST\r\n\r\n").as_bytes());
    assert_eq!(code, 403);
    assert!(!head.contains("access-control"), "{head}");
    let (code, head, _) = exchange(&rig, format!("OPTIONS /mcp HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n").as_bytes());
    assert_eq!(code, 405);
    assert!(!head.contains("access-control") && head.contains("allow: post"), "{head}");
    assert_eq!(exchange(&rig, format!("GET /mcp HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {token}\r\n\r\n").as_bytes()).0, 405, "the CLI asks for a stream with GET and is told there is none");
    assert_eq!(exchange(&rig, format!("DELETE /mcp HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\n\r\n").as_bytes()).0, 405);
    assert_eq!(exchange(&rig, format!("POST /other HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {token}\r\nContent-Length: 2\r\n\r\n{{}}").as_bytes()).0, 404);
    assert_eq!(exchange(&rig, format!("POST /mcp/x HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Length: 2\r\n\r\n{{}}").as_bytes()).0, 404);
}

#[test]
fn a_malformed_or_oversized_request_is_refused_by_its_head_without_reading_the_body() {
    let rig = rig();
    let token = rig.tokens.mint("s1", &rig.boss.id).unwrap();
    let port = rig.server.port();
    let head = |extra: &str| format!("POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nAuthorization: Bearer {token}\r\n{extra}\r\n");

    assert_eq!(exchange(&rig, head("").as_bytes()).0, 411, "no Content-Length");
    assert_eq!(exchange(&rig, head("Transfer-Encoding: chunked\r\n").as_bytes()).0, 501);
    assert_eq!(exchange(&rig, head("Content-Length: 2\r\nContent-Length: 2\r\n").as_bytes()).0, 501, "two lengths are not guessed between");
    assert_eq!(exchange(&rig, head("Content-Length: abc\r\n").as_bytes()).0, 400);
    assert_eq!(exchange(&rig, head("Content-Length: -1\r\n").as_bytes()).0, 400);
    // too large is said from the head alone: no body is sent, and the answer still comes
    let (code, _, _) = exchange(&rig, head(&format!("Content-Length: {}\r\n", MAX_BODY + 1)).as_bytes());
    assert_eq!(code, 413);
    assert_eq!(exchange(&rig, b"NOT HTTP AT ALL\r\n\r\n").0, 400);
    assert_eq!(exchange(&rig, format!("POST /mcp HTTP/2.0\r\nHost: 127.0.0.1:{port}\r\n\r\n").as_bytes()).0, 400);
    assert_eq!(exchange(&rig, format!("POST /mcp HTTP/1.1\r\nHost 127.0.0.1:{port}\r\n\r\n").as_bytes()).0, 400, "a header line without a colon");
    let (code, _, _) = exchange(&rig, format!("POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nX-Pad: {}\r\n\r\n", "a".repeat(20_000)).as_bytes());
    assert_eq!(code, 431, "headers are capped");
    assert_eq!(exchange(&rig, head("Content-Length: 3\r\n").as_bytes()).0, 408, "a body that never arrives is a timeout, not a wait for ever");
    // the largest body is served
    let pad = "x".repeat(MAX_BODY - 80);
    let body = format!(r#"{{"jsonrpc":"2.0","id":1,"method":"ping","pad":"{pad}"}}"#);
    assert!(body.len() <= MAX_BODY);
    assert_eq!(post(&rig, Some(&token), "", &body).0, 200);
}

#[test]
fn a_connection_that_says_nothing_is_dropped_and_does_not_hold_the_server() {
    let rig = rig_with_timeout(Duration::from_millis(300));
    let token = rig.tokens.mint("s1", &rig.boss.id).unwrap();
    let idle: Vec<TcpStream> = (0..8).map(|_| TcpStream::connect(rig.server.addr()).unwrap()).collect();
    // with eight connections silent, a real request is still answered, at once
    let started = Instant::now();
    assert_eq!(post(&rig, Some(&token), "", r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#).0, 200);
    assert!(started.elapsed() < Duration::from_secs(2), "{:?}", started.elapsed());
    // the silent ones are answered with a timeout and closed
    for mut s in idle {
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        let mut out = String::new();
        let _ = s.read_to_string(&mut out);
        assert!(out.starts_with("HTTP/1.1 400") || out.starts_with("HTTP/1.1 408"), "{out:?}");
    }
}

#[test]
fn many_sessions_at_once_are_served_and_each_is_itself() {
    let rig = Arc::new(rig());
    let boss = rig.tokens.mint("s-boss", &rig.boss.id).unwrap();
    let writer = rig.tokens.mint("s-writer", &rig.writer.id).unwrap();
    let mut threads = Vec::new();
    for i in 0..16 {
        let (rig, boss, writer) = (rig.clone(), boss.clone(), writer.clone());
        threads.push(std::thread::spawn(move || {
            if i % 2 == 0 {
                (true, call(&rig, &boss, "send_task", json!({"agent": "writer", "text": format!("task {i}")}))["isError"].as_bool().unwrap())
            } else {
                (false, call(&rig, &writer, "send_task", json!({"agent": "boss", "text": format!("task {i}")}))["isError"].as_bool().unwrap())
            }
        }));
    }
    let results: Vec<(bool, bool)> = threads.into_iter().map(|t| t.join().unwrap()).collect();
    assert_eq!(results.iter().filter(|(is_boss, err)| *is_boss && !*err).count(), 8, "the boss's eight went in, which is the cap for the writer");
    assert!(results.iter().filter(|(is_boss, _)| !*is_boss).all(|(_, err)| *err), "none of the writer's did: it answers to the boss");
    let store = HandoffStore::open(&rig.store_path).unwrap();
    assert_eq!(store.list("C:/work/app").unwrap().len(), 8);
}

#[test]
fn stopping_ends_the_listening_and_a_started_server_is_stopped_when_dropped() {
    let mut rig = rig();
    let addr = rig.server.addr();
    assert!(TcpStream::connect(addr).is_ok());
    rig.server.stop();
    assert!(TcpStream::connect_timeout(&addr, Duration::from_millis(500)).is_err(), "nothing listens after stop");
    rig.server.stop();

    let second = self::rig();
    let addr = second.server.addr();
    drop(second);
    assert!(TcpStream::connect_timeout(&addr, Duration::from_millis(500)).is_err(), "nothing listens after the server is dropped");
}

#[test]
fn connections_over_the_cap_are_closed_unanswered_at_once_and_the_ones_within_it_are_served() {
    let rig = rig_with_timeout(Duration::from_secs(3));
    let token = rig.tokens.mint("s1", &rig.boss.id).unwrap();
    // 32 connections are held open and silent; the ones after them are closed by the server without a word
    let held: Vec<TcpStream> = (0..32).map(|_| TcpStream::connect(rig.server.addr()).unwrap()).collect();
    std::thread::sleep(Duration::from_millis(300));
    let started = Instant::now();
    let mut closed = 0;
    for _ in 0..4 {
        let mut s = TcpStream::connect(rig.server.addr()).unwrap();
        s.set_read_timeout(Some(Duration::from_millis(1500))).unwrap();
        let mut out = Vec::new();
        if matches!(s.read_to_end(&mut out), Ok(_)) && out.is_empty() {
            closed += 1;
        }
    }
    assert_eq!(closed, 4, "each connection over the cap is closed with nothing said");
    assert!(started.elapsed() < Duration::from_millis(3000), "and at once, not after the timeout: {:?}", started.elapsed());
    // the held ones end by timing out, and then there is room again
    drop(held);
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(post(&rig, Some(&token), "", r#"{"jsonrpc":"2.0","id":1,"method":"ping"}"#).0, 200);
}

#[test]
fn the_time_limit_is_for_the_whole_request_so_a_connection_that_trickles_is_cut_and_does_not_hold_its_place() {
    let rig = rig_with_timeout(Duration::from_millis(300));
    let token = rig.tokens.mint("s-boss", &rig.boss.id).unwrap();
    let mut slow = TcpStream::connect(rig.server.addr()).unwrap();
    slow.set_read_timeout(Some(Duration::from_secs(6))).unwrap();
    let port = rig.server.port();
    slow.write_all(format!("POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nX-Slow: ").as_bytes()).unwrap();
    // one byte every 100 ms, for as long as the connection lets it: a limit that restarts on every byte never cuts it
    let mut writer = slow.try_clone().unwrap();
    let trickle = std::thread::spawn(move || {
        for _ in 0..60 {
            std::thread::sleep(Duration::from_millis(100));
            if writer.write_all(b"a").is_err() {
                return;
            }
        }
    });
    let started = Instant::now();
    let mut out = Vec::new();
    let _ = slow.read_to_end(&mut out);
    let took = started.elapsed();
    assert!(String::from_utf8_lossy(&out).starts_with("HTTP/1.1 408"), "a request that takes longer than the limit is answered 408: {:?}", String::from_utf8_lossy(&out));
    assert!(took < Duration::from_millis(2500), "cut at the limit (300 ms), not when it stopped sending: {took:?}");
    let _ = trickle.join();
    // and the server answers a real request at once
    let r = call(&rig, &token, "check_replies", json!({}));
    assert_eq!(r["isError"], json!(false));
}

#[test]
fn the_time_limit_covers_the_body_too_so_a_body_that_trickles_is_cut() {
    let rig = rig_with_timeout(Duration::from_millis(300));
    let token = rig.tokens.mint("s-boss", &rig.boss.id).unwrap();
    let mut slow = TcpStream::connect(rig.server.addr()).unwrap();
    slow.set_read_timeout(Some(Duration::from_secs(8))).unwrap();
    // a complete, authorised head that promises a body, which then comes one byte every 100 ms
    let head = format!("POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: 100\r\n\r\n", rig.server.port());
    slow.write_all(head.as_bytes()).unwrap();
    let mut writer = slow.try_clone().unwrap();
    let trickle = std::thread::spawn(move || {
        for _ in 0..100 {
            std::thread::sleep(Duration::from_millis(100));
            if writer.write_all(b" ").is_err() {
                return;
            }
        }
    });
    let started = Instant::now();
    let mut out = Vec::new();
    let _ = slow.read_to_end(&mut out);
    let took = started.elapsed();
    assert!(String::from_utf8_lossy(&out).starts_with("HTTP/1.1 408"), "a body that takes longer than the limit is answered 408: {:?}", String::from_utf8_lossy(&out));
    assert!(took < Duration::from_millis(2500), "cut at the limit (300 ms), not when the body was complete (10 s): {took:?}");
    let _ = trickle.join();
    let r = call(&rig, &token, "check_replies", json!({}));
    assert_eq!(r["isError"], json!(false));
}

#[test]
fn a_request_with_no_known_token_is_refused_by_its_head_before_its_body_is_waited_for() {
    let rig = rig_with_timeout(Duration::from_secs(5));
    let started = Instant::now();
    let raw = format!("POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nAuthorization: Bearer nobody\r\nContent-Type: application/json\r\nContent-Length: 100\r\n\r\n", rig.server.port());
    let (code, head, _) = exchange(&rig, raw.as_bytes());
    assert_eq!(code, 401, "{head}");
    assert!(started.elapsed() < Duration::from_secs(2), "answered without waiting for the 100 bytes of body: {:?}", started.elapsed());
}

#[test]
fn a_call_without_arguments_is_a_call_with_none_and_bytes_past_the_length_are_not_part_of_the_body() {
    let rig = rig();
    let token = rig.tokens.mint("s-boss", &rig.boss.id).unwrap();
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": "check_replies"}}).to_string();
    let (code, _, text) = post(&rig, Some(&token), "", &body);
    assert_eq!(code, 200, "{text}");
    assert_eq!(serde_json::from_str::<Value>(&text).unwrap()["result"]["isError"], json!(false), "{text}");
    // more bytes than Content-Length says, in the same write: the body is the length that was said
    let with_tail = format!("{body}GARBAGE-AFTER-THE-BODY");
    let raw = format!("POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{with_tail}", rig.server.port(), body.len());
    let (code, _, text) = exchange(&rig, raw.as_bytes());
    assert_eq!(code, 200, "{text}");
    assert_eq!(serde_json::from_str::<Value>(&text).unwrap()["result"]["isError"], json!(false), "the body that was read is the whole call and nothing after it: {text}");
}

#[test]
fn tokens_are_random_each_one_different_from_the_next_and_from_those_of_another_store() {
    let (a, b) = (Tokens::new(), Tokens::new());
    let mut seen = std::collections::HashSet::new();
    for n in 0..50 {
        for tokens in [&a, &b] {
            let t = tokens.mint(&format!("s{n}"), "agent").unwrap();
            assert!(seen.insert(t.clone()), "a token was made twice: {t}");
            assert_eq!(t.len(), 64);
        }
    }
    // neither a count nor the time: the bytes of two tokens do not share a prefix beyond chance
    let first = a.mint("p1", "agent").unwrap();
    let second = b.mint("p1", "agent").unwrap();
    assert_ne!(&first[..8], &second[..8]);
}
