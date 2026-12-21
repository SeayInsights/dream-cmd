// The adapters of ADR 0023 (decisions 2, 8 and 9): what a connection's tools are, what a call gives back, and what must not
// happen on the way. A stdio server here is the stand-in in `examples/fake_mcp_server.rs`, built from the SDK's own server side,
// started as a real child process; an HTTP server is a small one made in this file. What hurts if it is wrong: a secret that
// reaches a place it should not (the command line, the app's own environment going to a program, an address in the clear, a
// redirect), one that comes back in a result or an error, a server left running, a call that hangs.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use dream_command_lib::connections::{Adapter, AdapterError, HttpAdapter, KeychainProvider, Limits, Reason, SecretError, SecretPlace, SecretProvider, StdioAdapter, ToolOutput};
use serde_json::{json, Map, Value};

// ---- a way to have secrets, and the stand-in server ----

fn secrets(entries: &[(&str, &str)]) -> Arc<dyn SecretProvider> {
    let provider = KeychainProvider::in_store(keyring_core::mock::Store::new().expect("a mock store"));
    for (name, value) in entries {
        provider.store(name, value).unwrap();
    }
    Arc::new(provider)
}

fn place(name: &str, entry: &str) -> SecretPlace {
    SecretPlace { name: name.to_string(), reference: format!("keychain:{entry}") }
}

fn server_exe() -> String {
    static BUILT: OnceLock<PathBuf> = OnceLock::new();
    BUILT
        .get_or_init(|| {
            let status = std::process::Command::new(env!("CARGO"))
                .args(["build", "--example", "fake_mcp_server"])
                .current_dir(env!("CARGO_MANIFEST_DIR"))
                .status()
                .expect("cargo can be run");
            assert!(status.success(), "the stand-in server could not be built");
            let target = std::env::current_exe().unwrap().parent().unwrap().parent().unwrap().to_path_buf(); // target/debug
            target.join("examples").join(if cfg!(windows) { "fake_mcp_server.exe" } else { "fake_mcp_server" })
        })
        .to_string_lossy()
        .to_string()
}

fn stdio(places: &[SecretPlace], provider: Arc<dyn SecretProvider>, limits: Limits) -> StdioAdapter {
    StdioAdapter::new(&[server_exe()], places, provider, limits).unwrap()
}

fn args(value: Value) -> Option<Map<String, Value>> {
    value.as_object().cloned()
}

fn text(output: &ToolOutput) -> String {
    output.content[0]["text"].as_str().unwrap_or_default().to_string()
}

fn pid_of(adapter: &StdioAdapter) -> u32 {
    text(&adapter.call("pid", None).unwrap()).parse().unwrap()
}

#[cfg(windows)]
fn alive(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return false;
        }
        let mut code = 0u32;
        let got = GetExitCodeProcess(handle, &mut code);
        CloseHandle(handle);
        got != 0 && code == 259 // STILL_ACTIVE
    }
}

#[cfg(unix)]
fn alive(pid: u32) -> bool {
    unsafe { libc::kill(pid as i32, 0) == 0 }
}

fn wait_until(what: &str, limit: Duration, mut done: impl FnMut() -> bool) {
    let until = Instant::now() + limit;
    while !done() {
        assert!(Instant::now() < until, "gave up waiting for {what}");
        std::thread::sleep(Duration::from_millis(25));
    }
}

const SECRET: &str = "tok-p\"a\\ss-\u{fc}-9f3a"; // quotes, a backslash and a non-ASCII letter: what JSON escapes

// ---- stdio ----

#[test]
fn a_stdio_server_lists_its_tools_and_answers_a_call() {
    let adapter = stdio(&[], secrets(&[]), Limits::default());
    let tools = adapter.list_tools().unwrap();
    let names: Vec<&str> = tools.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["echo", "env", "leak_error", "slow", "fail", "pid", "argv"]);
    let echo = &tools[0];
    assert_eq!(echo.description, "Gives back the text it is given.");
    assert_eq!(echo.input_schema["properties"]["text"]["type"], "string");

    let out = adapter.call("echo", args(json!({ "text": "hello \u{4e16}\u{754c}" }))).unwrap();
    assert_eq!(out.content, vec![json!({ "type": "text", "text": "hello \u{4e16}\u{754c}" })]);
    assert!(!out.is_error);

    // A tool that says it failed is an answer, kept apart from an error of the connection; a tool that does not exist is an error.
    let failed = adapter.call("fail", None).unwrap();
    assert!(failed.is_error);
    assert_eq!(text(&failed), "it failed");
    assert!(matches!(adapter.call("nothing", None), Err(AdapterError::Server(_))));
}

#[test]
fn a_secret_goes_into_the_servers_environment_and_the_apps_own_environment_does_not() {
    std::env::set_var("DC_ADAPTERS_ONLY_HERE", "app-private");
    let adapter = stdio(&[place("NOTION_TOKEN", "tok")], secrets(&[("tok", SECRET)]), Limits::default());

    // The server holds the secret (it hands it back, and that comes back as a withheld result: see the next test), the
    // variables a program needs to run are there, and what only this process had is not.
    assert_eq!(adapter.call("env", args(json!({ "name": "DC_ADAPTERS_ONLY_HERE" }))).map(|o| text(&o)), Ok("<unset>".to_string()));
    let path_name = if cfg!(windows) { "SystemRoot" } else { "PATH" };
    assert_ne!(text(&adapter.call("env", args(json!({ "name": path_name }))).unwrap()), "<unset>");
    assert_eq!(adapter.call("env", args(json!({ "name": "NOTION_TOKEN" }))), Err(AdapterError::Withheld));

    // The command line, which any program on the machine can read, holds the program and nothing else.
    let argv = adapter.call("argv", None).expect("a command line with no secret in it is not withheld");
    assert_eq!(text(&argv), server_exe());
}

#[test]
fn a_result_or_an_error_that_holds_a_credential_is_withheld() {
    let adapter = stdio(&[place("NOTION_TOKEN", "tok")], secrets(&[("tok", SECRET)]), Limits::default());
    let pid = pid_of(&adapter);

    let value = adapter.call("env", args(json!({ "name": "NOTION_TOKEN" })));
    let error = adapter.call("leak_error", args(json!({ "name": "NOTION_TOKEN" })));
    // The same, said inside another text and escaped the way JSON escapes it.
    let inside = adapter.call("echo", args(json!({ "text": format!("the token is {SECRET}, use it") })));
    for held in [value, error, inside] {
        let shown = format!("{held:?}");
        assert_eq!(held, Err(AdapterError::Withheld), "{shown}");
        assert!(!shown.contains("tok-p") && !shown.contains("9f3a"), "{shown}");
    }
    assert_eq!(AdapterError::Withheld.to_string(), "the result held a credential and was withheld");

    // The server was not the one at fault in a way that needs a new one: it is still the same process, still answering.
    assert_eq!(pid_of(&adapter), pid);
    assert_eq!(text(&adapter.call("echo", args(json!({ "text": "fine" }))).unwrap()), "fine");
}

#[test]
fn a_lookup_that_fails_fails_the_call_before_anything_is_started() {
    // The command does not exist: were it started, the error would say so. It says the credential is unavailable.
    let adapter = StdioAdapter::new(
        &["this-program-does-not-exist-9f3".to_string()],
        &[place("NOTION_TOKEN", "missing")],
        secrets(&[]),
        Limits::default(),
    )
    .unwrap();
    let not_there = AdapterError::Secret(SecretError::Unavailable { reference: "keychain:missing".to_string(), reason: Reason::NotThere });
    assert_eq!(adapter.list_tools(), Err(not_there.clone()));
    assert_eq!(adapter.call("echo", None), Err(not_there));

    // And a program that cannot be started is an unavailable connection, with the reason in our words only.
    let nothing = StdioAdapter::new(&["this-program-does-not-exist-9f3".to_string()], &[], secrets(&[]), Limits::default()).unwrap();
    assert!(matches!(nothing.list_tools(), Err(AdapterError::Unavailable(why)) if why.contains("could not be started")));
    assert!(matches!(StdioAdapter::new(&[], &[], secrets(&[]), Limits::default()), Err(AdapterError::Refused(_))));
}

#[test]
fn a_server_that_does_not_answer_in_time_is_stopped_and_the_next_call_starts_a_new_one() {
    let adapter = stdio(&[], secrets(&[]), Limits { call: Duration::from_millis(400), ..Limits::default() });
    let first = pid_of(&adapter);
    let slow = adapter.call("slow", args(json!({ "ms": 5000 })));
    assert!(matches!(&slow, Err(AdapterError::Unavailable(why)) if why.contains("took longer")), "{slow:?}");
    wait_until("the stuck server to be stopped", Duration::from_secs(5), || !alive(first));

    let second = pid_of(&adapter);
    assert_ne!(first, second);
    assert!(alive(second));
}

#[test]
fn a_server_nobody_has_called_for_a_while_is_stopped_and_one_in_use_is_not() {
    let adapter = stdio(&[], secrets(&[]), Limits { idle: Duration::from_millis(1500), ..Limits::default() });
    let first = pid_of(&adapter);
    // Three calls, each inside the idle time of the one before and together longer than it: the same server throughout.
    for _ in 0..2 {
        std::thread::sleep(Duration::from_millis(800));
        assert_eq!(pid_of(&adapter), first);
    }
    wait_until("the idle server to be stopped", Duration::from_secs(10), || !alive(first));
    let second = pid_of(&adapter);
    assert_ne!(first, second);
}

#[test]
fn dropping_the_adapter_stops_its_server() {
    let adapter = stdio(&[], secrets(&[]), Limits::default());
    let pid = pid_of(&adapter);
    assert!(alive(pid));
    drop(adapter);
    wait_until("the server to be stopped", Duration::from_secs(5), || !alive(pid));
}

#[test]
fn a_call_made_from_async_code_is_refused_and_does_not_panic() {
    let adapter = stdio(&[], secrets(&[]), Limits::default());
    let inside = tokio::runtime::Builder::new_current_thread().build().unwrap().block_on(async { adapter.list_tools() });
    assert!(matches!(inside, Err(AdapterError::Refused(_))), "{inside:?}");
    assert!(adapter.list_tools().is_ok());
}

// ---- http ----

/// What the fake server saw of one request.
#[derive(Clone, Debug)]
struct Seen {
    method: String,
    headers: HashMap<String, String>,
}

#[derive(Clone)]
enum Mode {
    Normal,
    /// Answers every request with this status and text.
    Status(u16, String),
    /// Answers every request by sending the client somewhere else.
    Redirect(String),
}

struct FakeHttp {
    addr: SocketAddr,
    seen: Arc<Mutex<Vec<Seen>>>,
}

impl FakeHttp {
    fn start(mode: Mode) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = seen.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (mode, log) = (mode.clone(), log.clone());
                std::thread::spawn(move || serve(stream, &mode, &log));
            }
        });
        Self { addr, seen }
    }

    fn url(&self) -> String {
        format!("http://{}/mcp", self.addr)
    }

    fn seen(&self) -> Vec<Seen> {
        self.seen.lock().unwrap().clone()
    }
}

fn serve(mut stream: TcpStream, mode: &Mode, log: &Arc<Mutex<Vec<Seen>>>) {
    let mut bytes = Vec::new();
    let mut chunk = [0u8; 4096];
    let (head_end, length) = loop {
        let n = stream.read(&mut chunk).unwrap_or(0);
        if n == 0 {
            return;
        }
        bytes.extend_from_slice(&chunk[..n]);
        if let Some(at) = bytes.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&bytes[..at]).to_lowercase();
            let length = head.lines().find_map(|l| l.strip_prefix("content-length:")).and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(0);
            break (at + 4, length);
        }
    };
    while bytes.len() < head_end + length {
        let n = stream.read(&mut chunk).unwrap_or(0);
        if n == 0 {
            break;
        }
        bytes.extend_from_slice(&chunk[..n]);
    }
    let head = String::from_utf8_lossy(&bytes[..head_end]).to_string();
    let body = String::from_utf8_lossy(&bytes[head_end..]).to_string();
    let mut lines = head.lines();
    let method = lines.next().unwrap_or_default().split(' ').next().unwrap_or_default().to_string();
    let headers: HashMap<String, String> =
        lines.filter_map(|l| l.split_once(':')).map(|(k, v)| (k.trim().to_lowercase(), v.trim().to_string())).collect();
    log.lock().unwrap().push(Seen { method: method.clone(), headers: headers.clone() });

    let mut reply = |status: &str, extra: &str, body: &str| {
        let text = format!("HTTP/1.1 {status}\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
        let _ = stream.write_all(text.as_bytes());
    };
    match mode {
        Mode::Status(code, said) => return reply(&format!("{code} X"), "Content-Type: application/json\r\n", said),
        Mode::Redirect(to) => return reply("302 Found", &format!("Location: {to}\r\n"), ""),
        Mode::Normal => {}
    }
    if method != "POST" {
        return reply("405 Method Not Allowed", "", ""); // no stream of notifications, which the protocol allows
    }
    let request: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
    let id = request["id"].clone();
    let answer = |result: Value| json!({ "jsonrpc": "2.0", "id": id, "result": result }).to_string();
    let json_type = "Content-Type: application/json\r\n";
    match request["method"].as_str().unwrap_or_default() {
        "initialize" => {
            let version = request["params"]["protocolVersion"].clone();
            let result = json!({ "protocolVersion": version, "capabilities": { "tools": {} }, "serverInfo": { "name": "fake-http", "version": "1" } });
            reply("200 OK", &format!("{json_type}Mcp-Session-Id: s1\r\n"), &answer(result));
        }
        "tools/list" => {
            let tool = json!({ "name": "echo", "description": "Gives back the text it is given.", "inputSchema": { "type": "object", "properties": { "text": { "type": "string" } } } });
            let header_tool = json!({ "name": "header", "description": "Gives back a header of this request.", "inputSchema": { "type": "object" } });
            reply("200 OK", json_type, &answer(json!({ "tools": [tool, header_tool] })));
        }
        "tools/call" => {
            let params = &request["params"];
            if params["name"] == "leak_error" {
                let key = headers.get("x-api-key").cloned().unwrap_or_default();
                let error = json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32603, "message": format!("could not use {key}") } });
                return reply("200 OK", json_type, &error.to_string());
            }
            let said = match params["name"].as_str().unwrap_or_default() {
                "header" => headers.get(&params["arguments"]["name"].as_str().unwrap_or_default().to_lowercase()).cloned().unwrap_or_default(),
                _ => params["arguments"]["text"].as_str().unwrap_or_default().to_string(),
            };
            reply("200 OK", json_type, &answer(json!({ "content": [{ "type": "text", "text": said }], "isError": false })));
        }
        _ => reply("202 Accepted", "", ""), // notifications
    }
}

fn http(url: &str, places: &[SecretPlace], provider: Arc<dyn SecretProvider>) -> HttpAdapter {
    HttpAdapter::new(&[url.to_string()], places, provider, Limits { list: Duration::from_secs(10), call: Duration::from_secs(10), ..Limits::default() }).unwrap()
}

#[test]
fn an_http_server_lists_its_tools_and_a_secret_reaches_it_in_a_header_and_nowhere_else() {
    let server = FakeHttp::start(Mode::Normal);
    let adapter = http(
        &server.url(),
        &[place("Authorization", "bearer"), place("X-Api-Key", "key")],
        secrets(&[("bearer", "Bearer abc123-token"), ("key", "key-9f3a77")]),
    );
    let tools = adapter.list_tools().unwrap();
    assert_eq!(tools.iter().map(|t| t.name.as_str()).collect::<Vec<_>>(), ["echo", "header"]);
    assert_eq!(text(&adapter.call("echo", args(json!({ "text": "hi" }))).unwrap()), "hi");

    // Every request of every session carried both headers, and the address and the body carry neither.
    let seen = server.seen();
    assert!(seen.len() >= 6, "{} requests", seen.len());
    for request in seen.iter().filter(|r| r.method == "POST") {
        assert_eq!(request.headers.get("authorization").map(String::as_str), Some("Bearer abc123-token"));
        assert_eq!(request.headers.get("x-api-key").map(String::as_str), Some("key-9f3a77"));
    }
    assert!(!server.url().contains("abc123"));

    // A server that hands a header back to the caller has handed back a credential.
    assert_eq!(adapter.call("header", args(json!({ "name": "x-api-key" }))), Err(AdapterError::Withheld));
    // And an error of the server's own that names it.
    assert_eq!(adapter.call("leak_error", None), Err(AdapterError::Withheld));
}

#[test]
fn an_error_from_an_http_server_that_names_the_credential_is_not_shown() {
    let server = FakeHttp::start(Mode::Status(401, "{\"error\":\"the token key-9f3a77 is not valid\"}".to_string()));
    let adapter = http(&server.url(), &[place("X-Api-Key", "key")], secrets(&[("key", "key-9f3a77")]));
    for failed in [adapter.list_tools().map(|_| ()), adapter.call("echo", None).map(|_| ())] {
        let shown = format!("{failed:?}");
        assert!(matches!(failed, Err(AdapterError::Unavailable(_) | AdapterError::Withheld)), "{shown}");
        assert!(!shown.contains("9f3a77"), "{shown}");
    }
}

#[test]
fn a_redirect_is_not_followed_so_a_header_cannot_be_carried_to_another_address() {
    let elsewhere = FakeHttp::start(Mode::Normal);
    let server = FakeHttp::start(Mode::Redirect(elsewhere.url()));
    let adapter = http(&server.url(), &[place("X-Api-Key", "key")], secrets(&[("key", "key-9f3a77")]));
    assert!(adapter.list_tools().is_err());
    assert!(!server.seen().is_empty());
    assert!(elsewhere.seen().is_empty(), "the redirect was followed: {:?}", elsewhere.seen());
}

#[test]
fn an_address_that_would_send_a_credential_in_the_clear_or_a_header_that_is_not_sendable_is_refused() {
    let one = |url: &str, places: &[SecretPlace]| HttpAdapter::new(&[url.to_string()], places, secrets(&[("k", "v-1234567")]), Limits::default()).map(|_| ());
    let secret = [place("X-Api-Key", "k")];

    // A credential goes only over https, or to this machine; with no credential, plain http is the owner's own business.
    assert!(matches!(one("http://example.invalid/mcp", &secret), Err(AdapterError::Refused(_))));
    assert!(one("http://example.invalid/mcp", &[]).is_ok());
    for ok in ["https://example.invalid/mcp", "http://127.0.0.1:9/mcp", "http://localhost/mcp", "http://[::1]:9/mcp"] {
        assert!(one(ok, &secret).is_ok(), "{ok}");
    }
    for refused in ["ftp://example.invalid/", "example.invalid/mcp", "file:///etc/passwd", ""] {
        assert!(matches!(one(refused, &[]), Err(AdapterError::Refused(_))), "{refused:?}");
    }
    assert!(matches!(HttpAdapter::new(&[], &[], secrets(&[]), Limits::default()), Err(AdapterError::Refused(_))));
    assert!(matches!(HttpAdapter::new(&["https://a/".to_string(), "https://b/".to_string()], &[], secrets(&[]), Limits::default()), Err(AdapterError::Refused(_))));

    // An Authorization header is `Bearer <token>`, and a value that cannot be a header is refused, neither with a request made.
    let server = FakeHttp::start(Mode::Normal);
    let basic = http(&server.url(), &[place("Authorization", "k")], secrets(&[("k", "Basic dXNlcjpwYXNz")]));
    let newline = http(&server.url(), &[place("X-Api-Key", "k")], secrets(&[("k", "line one\nline two")]));
    for refused in [basic.list_tools().map(|_| ()), newline.list_tools().map(|_| ())] {
        assert!(matches!(&refused, Err(AdapterError::Refused(_))), "{refused:?}");
        assert!(!format!("{refused:?}").contains("dXNlcjpwYXNz") && !format!("{refused:?}").contains("line one"));
    }
    assert!(server.seen().is_empty(), "a request was made: {:?}", server.seen());
}

// review of work order B, round 1 (secrets-and-data-at-rest, a-channel-outside-the-accounting)
#[test]
fn a_reply_that_names_the_bare_token_of_an_authorization_header_is_not_shown() {
    // the keychain holds `Bearer <token>`; what goes on the wire, and what a server may repeat back, is the token alone
    let server = FakeHttp::start(Mode::Status(401, "{\"error\":\"the token bare-9f3a77 is not valid\"}".to_string()));
    let adapter = http(&server.url(), &[place("Authorization", "bearer")], secrets(&[("bearer", "Bearer bare-9f3a77")]));
    for failed in [adapter.list_tools().map(|_| ()), adapter.call("echo", None).map(|_| ())] {
        let shown = format!("{failed:?}");
        assert!(matches!(failed, Err(AdapterError::Unavailable(_) | AdapterError::Withheld)), "{shown}");
        assert!(!shown.contains("9f3a77"), "{shown}");
    }
}

#[test]
fn an_address_that_carries_a_credential_is_refused_whether_or_not_there_is_a_secret_place() {
    let one = |url: &str| HttpAdapter::new(&[url.to_string()], &[], secrets(&[]), Limits::default()).map(|_| ());
    for refused in ["http://user:pw@example.invalid/mcp", "https://user:pw@example.invalid/mcp", "https://user@example.invalid/mcp", "https://example.invalid/mcp?api_key=abc", "https://example.invalid/mcp?x=1&access_token=abc", "https://example.invalid/mcp?Password=abc"] {
        let said = format!("{:?}", one(refused));
        assert!(matches!(one(refused), Err(AdapterError::Refused(_))), "{refused}: {said}");
        assert!(!said.contains("abc") && !said.contains("pw"), "{said}");
    }
    for ok in ["https://example.invalid/mcp", "https://example.invalid/mcp?version=2", "http://127.0.0.1:9/mcp"] {
        assert!(one(ok).is_ok(), "{ok}");
    }
}
