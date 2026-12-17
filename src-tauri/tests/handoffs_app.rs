// Hand-offs in the app as it ships (ADR 0022): the real supervisor, agents store, hand-off store, loopback server and delivery,
// over the stand-in `claude`. A session that is an agent is started with the tools and a token of its own; the call a session
// makes reaches the server with that token; and what the call commits is delivered to the agent it is for as a fixed sentence.

mod support;

use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::time::Duration;

use dream_command_lib::agents::Agent;
use dream_command_lib::app_supervisor::AppSupervisor;
use dream_command_lib::gate::Gate;
use dream_command_lib::handoffs::{Handoff, Status};
use dream_command_lib::supervisor::claude::{Approvals, ClaudeOptions};
use serde_json::{json, Value};
use support::{fake_claude, wait_until, words, Dir};

const LIMIT: Duration = Duration::from_secs(30);
const TOKEN_ENV: &str = "DREAM_COMMAND_HANDOFF_TOKEN";

struct App {
    app: Arc<AppSupervisor>,
    work: std::path::PathBuf,
    _dir: Dir,
    boss: Agent,
    writer: Agent,
}

fn app() -> App {
    let dir = Dir::new();
    let work = dir.path().join("work");
    std::fs::create_dir(&work).unwrap();
    let options = ClaudeOptions { program: fake_claude(), approvals: Approvals::Refuse, ..ClaudeOptions::default() };
    let app = Arc::new(AppSupervisor::open(dir.path(), options, Arc::new(Gate::new(dir.path()))).unwrap());
    app.attach_delivery();
    let folder = work.to_string_lossy().to_string();
    let boss = app.create_agent(&folder, "boss", "claude", None, "").unwrap();
    let writer = app.create_agent(&folder, "writer", "claude", None, "").unwrap();
    let writer = app.set_agent_orchestrator(&writer.id, Some(&boss.id)).unwrap();
    App { app, work, _dir: dir, boss, writer }
}

impl App {
    fn folder(&self) -> String {
        self.work.to_string_lossy().to_string()
    }

    fn start(&self, agent: &Agent) -> String {
        self.app.start_agent(&agent.id).unwrap().session_id
    }

    fn log(&self, session: &str) -> String {
        words(&self.app.replay(session, 0).unwrap())
    }

    /// Sends a message and waits for the session to be idle again.
    fn turn(&self, session: &str, text: &str) -> String {
        let before = self.app.replay(session, 0).unwrap().len();
        self.app.send(session, text).unwrap();
        wait_until(&format!("the turn of {text:?} to end"), LIMIT, || {
            let log = self.app.replay(session, 0).unwrap();
            log[before..].iter().any(|e| matches!(e.kind, dream_command_lib::supervisor::protocol::EventKind::TurnEnded { .. }))
        });
        words(&self.app.replay(session, before as u64).unwrap())
    }

    fn token(&self, session: &str) -> String {
        let said = self.turn(session, &format!("envraw {TOKEN_ENV}"));
        said.split_once("=\"").and_then(|(_, v)| v.strip_suffix('"')).unwrap_or_else(|| panic!("no token in {said:?}")).to_string()
    }

    /// The address the CLI was told to call, as it was started with it.
    fn url(&self) -> String {
        let starts = std::fs::read_to_string(self.work.join(".fake-claude").join("starts.log")).unwrap();
        let from = starts.find("http://127.0.0.1:").expect("a start with the MCP configuration");
        starts[from..].split('"').next().unwrap().to_string()
    }

    fn post(&self, token: &str, body: &Value) -> (u16, Value) {
        let url = self.url();
        let host = url.trim_start_matches("http://").trim_end_matches("/mcp");
        let body = body.to_string();
        let raw = format!("POST /mcp HTTP/1.1\r\nHost: {host}\r\nContent-Type: application/json\r\nAuthorization: Bearer {token}\r\nContent-Length: {}\r\n\r\n{body}", body.len());
        let mut s = TcpStream::connect(host).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
        s.write_all(raw.as_bytes()).unwrap();
        let mut out = Vec::new();
        let _ = s.read_to_end(&mut out);
        let text = String::from_utf8_lossy(&out).to_string();
        let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
        (head.split(' ').nth(1).and_then(|c| c.parse().ok()).unwrap_or(0), serde_json::from_str(body).unwrap_or(Value::Null))
    }

    fn tool(&self, token: &str, tool: &str, args: Value) -> (bool, String) {
        let (code, v) = self.post(token, &json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": tool, "arguments": args}}));
        assert_eq!(code, 200, "{v}");
        (v["result"]["isError"].as_bool().unwrap(), v["result"]["content"][0]["text"].as_str().unwrap().to_string())
    }

    fn handoffs(&self) -> Vec<Handoff> {
        self.app.handoffs(&self.folder()).unwrap()
    }

    fn wait_status(&self, id: &str, want: Status) -> Handoff {
        let mut last = None;
        wait_until(&format!("hand-off {id} to be {want:?}"), LIMIT, || {
            last = self.app.handoff(id).ok();
            last.as_ref().is_some_and(|h| h.status == want)
        });
        last.unwrap()
    }

    fn session_of(&self, agent: &Agent) -> Option<String> {
        self.app.list().unwrap().into_iter().find(|s| s.agent_id.as_deref() == Some(agent.id.as_str())).map(|s| s.session_id)
    }
}

#[test]
fn a_task_reaches_an_agent_that_has_no_session_as_a_fixed_sentence_and_what_comes_of_it_comes_back_to_the_sender() {
    let a = app();
    let boss = a.start(&a.boss);
    let token = a.token(&boss);
    let (is_error, said) = a.tool(&token, "send_task", json!({"agent": "writer", "text": "rewrite the parser, SECRET-TASK-TEXT"}));
    assert!(!is_error, "{said}");
    let h = a.handoffs().remove(0);
    assert_eq!((h.sender_id.as_str(), h.target_id.as_str()), (a.boss.id.as_str(), a.writer.id.as_str()));

    // the writer had no session: one is started, as the writer, and told that a hand-off waits
    wait_until("the writer to have a session", LIMIT, || a.session_of(&a.writer).is_some());
    let writer = a.session_of(&a.writer).unwrap();
    wait_until("the writer to be told", LIMIT, || a.log(&writer).contains("waiting for you"));
    let told = a.log(&writer);
    assert!(told.contains(&h.id) && told.contains("read_handoff") && told.contains("\"boss\""), "{told}");
    assert!(!told.contains("SECRET-TASK-TEXT"), "the task is not in the writer's input: {told}");
    let log = a.app.replay(&writer, 0).unwrap();
    assert!(log.iter().any(|e| matches!(&e.kind, dream_command_lib::supervisor::protocol::EventKind::MessageSent { from, .. } if from == "dream-command")), "said by Dream Command, not by the owner");

    // the stand-in's turn ended without a reply: the hand-off failed with that reason, and the boss is told
    let failed = a.wait_status(&h.id, Status::Failed);
    assert!(failed.failure.unwrap().contains("ended its turn without answering"));
    wait_until("the boss to be told", LIMIT, || a.log(&boss).contains("failed"));
    assert!(a.log(&boss).contains(&h.id));

    // the writer's session ends; a second task finds the agent with no live session, and starts a new one
    a.app.end(&writer).unwrap();
    let (is_error, said) = a.tool(&token, "send_task", json!({"agent": "writer", "text": "and once more"}));
    assert!(!is_error, "{said}");
    let second = a.handoffs().remove(0);
    assert_ne!(second.id, h.id);
    wait_until("the writer to be told again, in a session of its own", LIMIT, || a.app.list().unwrap().iter().any(|s| s.agent_id.as_deref() == Some(a.writer.id.as_str()) && s.session_id != writer && a.log(&s.session_id).contains(&second.id)));

    // the sessions were started with the tools: every start of an agent carries the configuration
    let starts = std::fs::read_to_string(a.work.join(".fake-claude").join("starts.log")).unwrap();
    assert_eq!(starts.lines().filter(|l| l.contains("--mcp-config")).count(), 3, "{starts}");
}

#[test]
fn an_answer_given_by_the_agent_reaches_the_sender_as_a_sentence_and_the_agent_is_not_told_of_a_task_it_answered() {
    let a = app();
    let boss = a.start(&a.boss);
    let boss_token = a.token(&boss);
    let writer = a.start(&a.writer);
    let writer_token = a.token(&writer);
    // the writer is mid-turn when the task arrives
    a.app.send(&writer, "hang").unwrap();
    wait_until("the writer to be running", LIMIT, || a.app.list().unwrap().iter().any(|s| s.session_id == writer && s.state == dream_command_lib::supervisor::protocol::SessionState::Running));
    let (is_error, said) = a.tool(&boss_token, "send_task", json!({"agent": "writer", "text": "check the parser"}));
    assert!(!is_error, "{said}");
    let id = a.handoffs().remove(0).id;
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(a.app.handoff(&id).unwrap().status, Status::Sent, "nothing is said to a session that is mid-turn");

    let (is_error, said) = a.tool(&writer_token, "reply", json!({"id": id, "text": "the parser is fine, SECRET-REPLY-TEXT"}));
    assert!(!is_error, "{said}");
    assert_eq!(a.app.handoff(&id).unwrap().status, Status::Replied);
    wait_until("the boss to be told", LIMIT, || a.log(&boss).contains("was answered"));
    let told = a.log(&boss);
    assert!(told.contains(&id) && told.contains("read_handoff") && !told.contains("SECRET-REPLY-TEXT"), "the answer is read with a tool: {told}");

    // the writer's turn ends; it is not told about a task it has answered
    a.app.interrupt(&writer).unwrap();
    std::thread::sleep(Duration::from_millis(800));
    assert!(!a.log(&writer).contains("waiting for you"), "{}", a.log(&writer));
}

#[test]
fn a_session_that_is_not_an_agent_has_no_tools_and_a_token_stops_working_when_its_session_ends() {
    let a = app();
    let boss = a.start(&a.boss);
    let token = a.token(&boss);
    let (is_error, _) = a.tool(&token, "check_replies", json!({}));
    assert!(!is_error);
    let (code, _) = a.post("0000000000000000000000000000000000000000000000000000000000000000", &json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}));
    assert_eq!(code, 401, "a token nobody was given");

    a.app.end(&boss).unwrap();
    wait_until("the token to be refused", LIMIT, || a.post(&token, &json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"})).0 == 401);

    let plain = a.app.start(&a.folder()).unwrap().session_id;
    let said = a.turn(&plain, &format!("envraw {TOKEN_ENV}"));
    assert!(said.contains("is not set"), "{said}");
}

#[test]
fn the_window_reads_the_hand_offs_of_a_project_and_one_by_its_id_and_nothing_else() {
    let a = app();
    let boss = a.start(&a.boss);
    let token = a.token(&boss);
    assert!(a.handoffs().is_empty());
    let (is_error, _) = a.tool(&token, "send_task", json!({"agent": "writer", "text": "write the parser"}));
    assert!(!is_error);
    let all = a.handoffs();
    assert_eq!(all.len(), 1);
    assert_eq!(a.app.handoff(&all[0].id).unwrap().task, "write the parser", "the task in full");
    assert_eq!(a.app.handoff("h-nothing").unwrap_err().code, "unknown_handoff");
    assert_eq!(a.app.handoffs("C:/a-folder-that-does-not-exist-4821").unwrap_err().code, "bad_folder");
}

#[test]
fn shutting_down_stops_the_server_and_delivery() {
    let a = app();
    let boss = a.start(&a.boss);
    let _ = a.token(&boss);
    let url = a.url();
    let host = url.trim_start_matches("http://").trim_end_matches("/mcp").to_string();
    assert!(TcpStream::connect(&host).is_ok());
    a.app.shutdown();
    let addr: std::net::SocketAddr = host.parse().unwrap();
    assert!(TcpStream::connect_timeout(&addr, Duration::from_millis(500)).is_err(), "nothing listens after the shutdown");
}

fn code_of(path: &str) -> String {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(root.join(path)).unwrap_or_else(|e| panic!("{path}: {e}"));
    text.lines().filter(|l| !l.trim_start().starts_with("//")).collect::<Vec<_>>().join("\n")
}

#[test]
fn the_window_has_two_read_commands_each_one_call_and_each_registered() {
    // The window reads the hand-offs and cannot send, answer or fail one. This reads the code: a guard against adding the way, not a proof.
    let commands = code_of("src/commands/handoffs.rs");
    let handlers: Vec<&str> = commands.lines().filter_map(|l| l.trim().strip_prefix("pub async fn ")).filter_map(|l| l.split('(').next()).filter(|n| n.starts_with("handoff_")).collect();
    assert_eq!(handlers, ["handoff_list", "handoff_read"]);
    let lib = code_of("src/lib.rs");
    let list = &lib[lib.find("generate_handler![").expect("lib.rs has a handler list")..];
    let list = &list[..list.find(']').unwrap()];
    for name in &handlers {
        assert!(list.contains(&format!("{name},")), "{name} is not in the handler list of lib.rs");
    }
    for (name, call) in [("handoff_list", "list_in(&state, project).await"), ("handoff_read", "read_in(&state, id).await")] {
        let at = commands.find(&format!("pub async fn {name}(")).unwrap();
        let body = &commands[at..];
        let body = &body[body.find('{').unwrap()..body.find("\n}").unwrap()];
        assert_eq!(body.trim_matches(|c: char| c == '{' || c.is_whitespace()), call, "{name} must be that one call");
    }
    // the functions behind them only read the store
    let app = code_of("src/app_supervisor.rs");
    let at = app.find("pub fn handoffs(").unwrap();
    let reading = &app[at..at + 900];
    for word in ["send(", "reply(", "fail(", "mark_delivered(", "read_as("] {
        assert!(!reading.contains(word), "the window's reads call {word}");
    }
}

#[test]
fn the_read_commands_do_the_work_with_what_the_window_sends() {
    use dream_command_lib::commands::handoffs::{list_in, read_in};
    let a = app();
    let boss = a.start(&a.boss);
    let token = a.token(&boss);
    let (is_error, _) = a.tool(&token, "send_task", json!({"agent": "writer", "text": "write the parser"}));
    assert!(!is_error);
    let state = dream_command_lib::commands::sessions::SessionsState::new();
    state.install(Ok(a.app.clone()));
    let listed = tauri::async_runtime::block_on(list_in(&state, a.folder())).unwrap();
    assert_eq!(listed.len(), 1);
    let read = tauri::async_runtime::block_on(read_in(&state, listed[0].id.clone())).unwrap();
    assert_eq!((read.task.as_str(), read.sender_id.as_str()), ("write the parser", a.boss.id.as_str()));
    assert_eq!(tauri::async_runtime::block_on(read_in(&state, "nothing".to_string())).unwrap_err().code, "unknown_handoff");
    // with no supervisor, each says why
    let none = dream_command_lib::commands::sessions::SessionsState::new();
    assert_eq!(tauri::async_runtime::block_on(list_in(&none, a.folder())).unwrap_err().code, "log_unavailable");
}
