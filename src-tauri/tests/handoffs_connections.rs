// The connection tools on the hand-offs server (ADR 0023 decisions 3 and 6): the server lists, for the agent a token belongs to,
// the hand-off tools and the connection tools allowed to that agent, and a call to one reaches the connection. What hurts if it is
// wrong: an agent listed or able to call a tool that was not allowed to it, a refusal that tells the model whether a tool exists,
// a tool named so that the model cannot use it, and tools that never appear because the gateway is attached after the server starts.

mod support;

use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::{Arc, Mutex};

use dream_command_lib::agents::Agent;
use dream_command_lib::connections::{Adapter, AdapterError, ConnectionKind, ConnectionStore, Connections, NewConnection, Tool, ToolOutput};
use dream_command_lib::handoffs::mcp::{self, Answer};
use dream_command_lib::handoffs::server::{HandoffServer, Tokens};
use dream_command_lib::handoffs::tools::{ConnectionTools, HandoffTools, Notifier, Roster};
use dream_command_lib::handoffs::{Handoff, HandoffStore};
use serde_json::{json, Map, Value};
use support::Dir;

/// The two agents of the tests are on the roster: an agent that is not on it has no connection tools (work order B review, round 1).
struct NoRoster;
impl Roster for NoRoster {
    fn get(&self, id: &str) -> Option<Agent> {
        ["boss", "writer"].contains(&id).then(|| Agent { id: id.to_string(), project: "p".to_string(), name: id.to_string(), backend: "claude".to_string(), model: None, role: String::new(), orchestrator_id: None, profile: None, tool_rules: Default::default() })
    }
    fn by_name(&self, _: &str, _: &str) -> Option<Agent> {
        None
    }
    fn subordinates(&self, _: &str) -> Vec<Agent> {
        vec![]
    }
}

struct Quiet;
impl Notifier for Quiet {
    fn handoff_sent(&self, _: &Handoff) {}
    fn handoff_replied(&self, _: &Handoff) {}
}

type Calls = Arc<Mutex<Vec<(String, Option<Map<String, Value>>)>>>;

/// A connection with the tools it was given; a call to it is written down, and fails when the tool is named "breaks".
struct Fake {
    tools: Vec<Tool>,
    calls: Calls,
}

impl Adapter for Fake {
    fn list_tools(&self) -> Result<Vec<Tool>, AdapterError> {
        Ok(self.tools.clone())
    }
    fn call(&self, tool: &str, arguments: Option<Map<String, Value>>) -> Result<ToolOutput, AdapterError> {
        self.calls.lock().unwrap().push((tool.to_string(), arguments));
        if tool == "breaks" {
            return Err(AdapterError::Unavailable("the server did not answer".to_string()));
        }
        Ok(ToolOutput { content: vec![json!({"type": "text", "text": format!("{tool} done")})], structured: Some(json!({"ok": true})), is_error: false })
    }
}

fn tool(name: &str) -> Tool {
    Tool { name: name.to_string(), description: format!("{name} of the service"), input_schema: json!({"type": "object"}) }
}

struct Rig {
    _dir: Dir,
    tools: Arc<HandoffTools>,
    service: Arc<Connections>,
    calls: Calls,
}

/// A connection "notion" offering `search`, `breaks`, one name too long for the model and one with a dot; every tool is stored by
/// a refresh, and the ones named are allowed to the agent `boss` (the agent `writer` is allowed nothing).
fn rig(allowed_to_boss: &[&str]) -> Rig {
    let dir = Dir::new();
    let calls: Calls = Arc::default();
    let served = vec![tool("search"), tool("breaks"), tool(&"x".repeat(60)), tool("page.read")];
    let (seen, made) = (calls.clone(), served);
    let store = ConnectionStore::open(&dir.path().join("connections.db")).unwrap();
    let service = Arc::new(Connections::with_adapters(store, Box::new(move |_| Ok(Arc::new(Fake { tools: made.clone(), calls: seen.clone() }) as Arc<dyn Adapter>))));
    let connection = service.add(&NewConnection { name: "notion".to_string(), kind: ConnectionKind::McpStdio, address: vec!["server".to_string()], secrets: vec![] }).unwrap();
    service.refresh(&connection.id).unwrap();
    for name in allowed_to_boss {
        service.allow("boss", &connection.id, name).unwrap();
    }
    let handoffs = Arc::new(Mutex::new(HandoffStore::open(&dir.path().join("handoffs.db")).unwrap()));
    Rig { tools: Arc::new(HandoffTools::new(handoffs, Arc::new(NoRoster), Arc::new(Quiet))), service, calls, _dir: dir }
}

fn ask(rig: &Rig, agent: &str, method: &str, params: Value) -> Value {
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}).to_string();
    let gateway: &dyn ConnectionTools = &*rig.service;
    let Answer::Json(text) = mcp::handle_with(&rig.tools, Some(gateway), agent, &|_| true, &body) else { panic!("answered") };
    serde_json::from_str(&text).unwrap()
}

fn names(listed: &Value) -> Vec<String> {
    let mut all: Vec<String> = listed["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap().to_string()).collect();
    all.sort();
    all
}

#[test]
fn an_agent_is_listed_its_hand_off_tools_and_the_connection_tools_allowed_to_it_and_no_others() {
    let rig = rig(&["search"]);
    assert_eq!(names(&ask(&rig, "boss", "tools/list", json!({}))), ["check_replies", "notion__search", "read_handoff", "register_agent", "reply", "send_task"]);
    // another agent was allowed nothing: it has the hand-off tools only
    assert_eq!(names(&ask(&rig, "writer", "tools/list", json!({}))), ["check_replies", "read_handoff", "register_agent", "reply", "send_task"]);
    let listed = ask(&rig, "boss", "tools/list", json!({}));
    let mine = listed["result"]["tools"].as_array().unwrap().iter().find(|t| t["name"] == "notion__search").unwrap();
    assert_eq!((mine["description"].as_str(), mine["inputSchema"].clone()), (Some("search of the service"), json!({"type": "object"})));
}

#[test]
fn a_call_to_an_offered_tool_reaches_the_connection_and_gives_back_what_it_said() {
    let rig = rig(&["search"]);
    let answer = ask(&rig, "boss", "tools/call", json!({"name": "notion__search", "arguments": {"q": "plan"}}));
    assert_eq!(answer["result"]["isError"], json!(false));
    assert_eq!(answer["result"]["content"], json!([{"type": "text", "text": "search done"}]));
    assert_eq!(answer["result"]["structuredContent"], json!({"ok": true}));
    assert_eq!(rig.calls.lock().unwrap().clone(), vec![("search".to_string(), json!({"q": "plan"}).as_object().cloned())]);
}

#[test]
fn a_tool_that_is_not_offered_and_one_that_does_not_exist_are_refused_in_the_same_words_and_the_connection_is_not_asked() {
    let rig = rig(&["search"]);
    // `breaks` exists on the connection but was not allowed to this agent; `nothing` does not exist at all
    let not_allowed = ask(&rig, "boss", "tools/call", json!({"name": "notion__breaks", "arguments": {}}));
    let absent = ask(&rig, "boss", "tools/call", json!({"name": "notion__nothing", "arguments": {}}));
    assert_eq!(not_allowed["error"]["message"].as_str().unwrap().replace("breaks", "X"), absent["error"]["message"].as_str().unwrap().replace("nothing", "X"));
    // allowed to boss, but this is another agent
    let other = ask(&rig, "writer", "tools/call", json!({"name": "notion__search", "arguments": {}}));
    assert!(other["error"].is_object() && other["result"].is_null(), "{other}");
    assert!(rig.calls.lock().unwrap().is_empty(), "nothing reached the connection");
}

#[test]
fn a_tool_the_model_cannot_name_is_not_offered_even_when_it_was_allowed() {
    // 60 characters is too long once `mcp__dream-command__notion__` is put in front, and a dot is not in the names a model may use
    let long = "x".repeat(60);
    let rig = rig(&["search", &long, "page.read"]);
    assert_eq!(names(&ask(&rig, "boss", "tools/list", json!({}))), ["check_replies", "notion__search", "read_handoff", "register_agent", "reply", "send_task"]);
    let refused = ask(&rig, "boss", "tools/call", json!({"name": "notion__page.read", "arguments": {}}));
    assert!(refused["error"].is_object(), "{refused}");
}

#[test]
fn a_call_the_connection_fails_is_a_refusal_the_model_can_read() {
    let rig = rig(&["breaks"]);
    let answer = ask(&rig, "boss", "tools/call", json!({"name": "notion__breaks", "arguments": {}}));
    assert_eq!(answer["result"]["isError"], json!(true));
    assert!(answer["result"]["content"][0]["text"].as_str().unwrap().contains("the server did not answer"), "{answer}");
}

fn list_over_http(server: &HandoffServer, token: &str) -> Vec<String> {
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"}).to_string();
    let raw = format!("POST /mcp HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nAuthorization: Bearer {token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", server.port(), body.len());
    let mut stream = TcpStream::connect(server.addr()).unwrap();
    stream.write_all(raw.as_bytes()).unwrap();
    let mut text = String::new();
    stream.read_to_string(&mut text).unwrap();
    names(&serde_json::from_str::<Value>(text.split("\r\n\r\n").nth(1).unwrap()).unwrap())
}

#[test]
fn the_server_lists_the_connection_tools_once_the_gateway_is_attached_and_not_before() {
    let rig = rig(&["search"]);
    let tokens = Arc::new(Tokens::new());
    let server = HandoffServer::start(rig.tools.clone(), tokens.clone()).unwrap();
    let token = tokens.mint("s1", "boss").unwrap();
    assert_eq!(list_over_http(&server, &token), ["check_replies", "read_handoff", "register_agent", "reply", "send_task"], "the app starts the server before the connections are open");
    *server.connections().write().unwrap() = Some(rig.service.clone() as Arc<dyn ConnectionTools>);
    assert_eq!(list_over_http(&server, &token), ["check_replies", "notion__search", "read_handoff", "register_agent", "reply", "send_task"]);
}
