// A session that is an agent is started with the hand-off tools (ADR 0022): the MCP configuration on the CLI's command line,
// a token of its own in its environment and nowhere else, and the token revoked when its process is stopped. Against the
// stand-in `claude`, which writes down its arguments and its environment.

mod support;

use std::sync::Arc;

use dream_command_lib::handoffs::access::{mcp_config, HandoffAccess};
use dream_command_lib::handoffs::server::{Tokens, TOKEN_ENV};
use dream_command_lib::handoffs::tools::{ConnectionOutput, ConnectionSlot, ConnectionTools, ListedTool};
use dream_command_lib::supervisor::backend::{StartSpec, ToolAccess, ToolAccessProvider};
use dream_command_lib::supervisor::claude::{ClaudeFactory, ClaudeOptions};
use serde_json::json;
use support::{fake_claude, wait_until, Rig};

const URL: &str = "http://127.0.0.1:48999/mcp";

fn rig() -> (Rig, Arc<Tokens>) {
    let tokens = Arc::new(Tokens::new());
    let factory = ClaudeFactory::new(ClaudeOptions { program: fake_claude(), ..ClaudeOptions::default() }).with_instructions(Arc::new(|_: &str| Ok(None))).with_tool_access(Arc::new(HandoffAccess::new(URL.to_string(), tokens.clone())));
    (Rig::with_factory(Arc::new(factory), None), tokens)
}

fn start_agent(rig: &Rig, id: &str, agent: Option<&str>) {
    let mut command = json!({"type": "start_session", "session_id": id, "backend": "claude", "cwd": rig.work_text()});
    if let Some(agent) = agent {
        command["agent_id"] = json!(agent);
    }
    rig.ok(command);
}

fn starts(rig: &Rig) -> Vec<String> {
    std::fs::read_to_string(rig.work.join(".fake-claude").join("starts.log")).unwrap_or_default().lines().map(str::to_string).collect()
}

fn token_of(rig: &Rig, id: &str) -> Option<String> {
    let said = rig.said(id, &format!("envraw {TOKEN_ENV}"));
    said.split_once("=\"").and_then(|(_, v)| v.strip_suffix('"')).map(str::to_string)
}

#[test]
fn the_configuration_names_one_http_server_and_the_token_only_by_its_variable() {
    let config: serde_json::Value = serde_json::from_str(&mcp_config(URL)).unwrap();
    let server = &config["mcpServers"]["dream-command"];
    assert_eq!(config["mcpServers"].as_object().unwrap().len(), 1);
    assert_eq!((server["type"].as_str(), server["url"].as_str()), (Some("http"), Some(URL)));
    assert_eq!(server["headers"]["Authorization"], "Bearer ${DREAM_COMMAND_HANDOFF_TOKEN}");
    assert_eq!(server["headers"].as_object().unwrap().len(), 1);
}

#[test]
fn an_agent_session_is_started_with_the_configuration_and_a_token_in_its_environment_only() {
    let (rig, tokens) = rig();
    start_agent(&rig, "s1", Some("a-boss"));
    let token = token_of(&rig, "s1").expect("the session has the token in its environment");
    assert_eq!(token.len(), 64);
    assert_eq!(tokens.agent_for(&token), Some("a-boss".to_string()), "the token names the session's agent");

    let line = starts(&rig).into_iter().next().unwrap();
    let args: Vec<&str> = line.split(' ').collect();
    let at = line.find("--mcp-config ").expect("the CLI is started with --mcp-config");
    assert!(line[at..].contains(URL) && line[at..].contains("${DREAM_COMMAND_HANDOFF_TOKEN}"), "{line}");
    assert!(!line.contains(&token), "the token is on no command line");
    assert!(args.contains(&"--session-id"), "{line}");
    assert_eq!(tokens.len(), 1);
}

#[test]
fn a_session_that_is_not_an_agent_gets_no_tools_and_no_token() {
    let (rig, tokens) = rig();
    start_agent(&rig, "plain", None);
    assert_eq!(token_of(&rig, "plain"), None, "no token in the environment");
    assert!(!starts(&rig)[0].contains("--mcp-config"), "{:?}", starts(&rig));
    assert!(tokens.is_empty());
}

#[test]
fn the_token_stops_working_when_the_process_is_stopped_and_a_restart_has_a_token_of_its_own() {
    let (rig, tokens) = rig();
    start_agent(&rig, "s1", Some("a-boss"));
    let first = token_of(&rig, "s1").unwrap();
    assert_eq!(tokens.agent_for(&first), Some("a-boss".to_string()));

    // suspended: the process is stopped, and its token with it
    rig.ok(json!({"type": "suspend", "session_id": "s1"}));
    assert_eq!(tokens.agent_for(&first), None, "a stopped process's token is dead");
    assert!(tokens.is_empty());

    // resumed: a new process, a new token, and it works; the old one still does not
    rig.ok(json!({"type": "resume", "session_id": "s1"}));
    let second = token_of(&rig, "s1").unwrap();
    assert_ne!(first, second);
    assert_eq!(tokens.agent_for(&second), Some("a-boss".to_string()));
    assert_eq!(tokens.agent_for(&first), None);
    // the start that resumed it carried the configuration too
    let all = starts(&rig);
    assert!(all.iter().filter(|l| l.contains("--mcp-config")).count() >= 2, "{all:?}");
    assert!(all.iter().all(|l| !l.contains(&first) && !l.contains(&second)), "no token is on a command line");

    // ended: gone
    rig.ok(json!({"type": "end", "session_id": "s1"}));
    assert_eq!(tokens.agent_for(&second), None);
    assert!(tokens.is_empty());
}

#[test]
fn two_agent_sessions_have_two_tokens_that_name_their_own_agents() {
    let (rig, tokens) = rig();
    start_agent(&rig, "s1", Some("a-boss"));
    start_agent(&rig, "s2", Some("a-writer"));
    let (one, two) = (token_of(&rig, "s1").unwrap(), token_of(&rig, "s2").unwrap());
    assert_ne!(one, two);
    assert_eq!((tokens.agent_for(&one), tokens.agent_for(&two)), (Some("a-boss".to_string()), Some("a-writer".to_string())));
    rig.ok(json!({"type": "end", "session_id": "s1"}));
    assert_eq!((tokens.agent_for(&one), tokens.agent_for(&two)), (None, Some("a-writer".to_string())), "one session ending does not take the other's token");
}

/// A provider that offers its tools to every session it is asked about, as a careless one might.
struct Everyone;

impl ToolAccessProvider for Everyone {
    fn access_for(&self, _spec: &StartSpec) -> Option<ToolAccess> {
        Some(ToolAccess { mcp_config: mcp_config(URL), env: vec![(TOKEN_ENV.to_string(), "t".repeat(64))], release: Box::new(|| {}), strict_mcp: false })
    }
}

#[test]
fn the_claude_backend_offers_the_tools_to_a_session_that_is_an_agent_whatever_a_provider_says() {
    let factory = ClaudeFactory::new(ClaudeOptions { program: fake_claude(), ..ClaudeOptions::default() }).with_instructions(Arc::new(|_: &str| Ok(None))).with_tool_access(Arc::new(Everyone));
    let rig = Rig::with_factory(Arc::new(factory), None);
    start_agent(&rig, "plain", None);
    assert_eq!(token_of(&rig, "plain"), None, "a session that is no agent has no token even from a provider that would give one");
    assert!(!starts(&rig)[0].contains("--mcp-config"), "{:?}", starts(&rig));
    start_agent(&rig, "agent", Some("a-boss"));
    assert_eq!(token_of(&rig, "agent"), Some("t".repeat(64)));
}

fn spec(session: &str, agent: Option<&str>) -> StartSpec {
    StartSpec { session_id: session.to_string(), backend: "claude".to_string(), cwd: ".".to_string(), resume: false, had_messages: false, agent_id: agent.map(str::to_string), model: None }
}

#[test]
fn the_provider_gives_a_token_only_to_an_agent_and_a_late_release_does_not_take_a_newer_token() {
    let tokens = Arc::new(Tokens::new());
    let access = HandoffAccess::new(URL.to_string(), tokens.clone());
    assert!(access.access_for(&spec("s1", None)).is_none(), "no agent, no tools");
    assert!(tokens.is_empty());

    // a session started again before the first process's release has run: the release of the first must leave the second's token
    let first = access.access_for(&spec("s1", Some("a-boss"))).unwrap();
    let second = access.access_for(&spec("s1", Some("a-boss"))).unwrap();
    let (t1, t2) = (first.env[0].1.clone(), second.env[0].1.clone());
    assert_ne!(t1, t2);
    assert_eq!(tokens.agent_for(&t1), None, "minting again retired the first");
    (first.release)();
    assert_eq!(tokens.agent_for(&t2), Some("a-boss".to_string()), "the first process stopping late does not take the second's token");
    (second.release)();
    assert_eq!(tokens.agent_for(&t2), None);
    assert!(format!("{second:?}").contains("DREAM_COMMAND_HANDOFF_TOKEN") && !format!("{second:?}").contains(&t2), "a ToolAccess printed shows the name of the variable and never the token");
}

#[test]
fn a_process_that_cannot_be_started_leaves_no_token_behind() {
    let tokens = Arc::new(Tokens::new());
    let factory = ClaudeFactory::new(ClaudeOptions { program: "definitely-not-a-program-5180".into(), ..ClaudeOptions::default() }).with_instructions(Arc::new(|_: &str| Ok(None))).with_tool_access(Arc::new(HandoffAccess::new(URL.to_string(), tokens.clone())));
    let rig = Rig::with_factory(Arc::new(factory), None);
    let _ = rig.call(json!({"type": "start_session", "session_id": "s1", "backend": "claude", "cwd": rig.work_text(), "agent_id": "a-boss"}));
    assert!(tokens.is_empty(), "the start failed, so the token it was minted is revoked");
}

/// Connections of which only the agent `a-strict` has the strict-mode switch on.
struct StrictFor;

impl ConnectionTools for StrictFor {
    fn offered_to(&self, _: &str) -> Vec<ListedTool> {
        vec![]
    }
    fn call_for(&self, _: &str, _: &str, _: serde_json::Value) -> Option<ConnectionOutput> {
        None
    }
    fn strict(&self, agent: &str) -> bool {
        agent == "a-strict"
    }
}

#[test]
fn an_agent_whose_strict_switch_is_on_is_started_with_only_the_gateway_as_its_mcp_server_and_no_other_agent_is() {
    let slot: ConnectionSlot = Arc::new(std::sync::RwLock::new(None));
    let tokens = Arc::new(Tokens::new());
    let factory = ClaudeFactory::new(ClaudeOptions { program: fake_claude(), ..ClaudeOptions::default() })
        .with_instructions(Arc::new(|_: &str| Ok(None)))
        .with_tool_access(Arc::new(HandoffAccess::new(URL.to_string(), tokens).with_connections(slot.clone())));
    let rig = Rig::with_factory(Arc::new(factory), None);
    // before the connections are attached nobody is strict: the switch is read from them
    start_agent(&rig, "before", Some("a-strict"));
    let started = |n: usize| wait_until("the stand-in to write down its start", std::time::Duration::from_secs(20), || starts(&rig).len() >= n);
    started(1);
    assert!(!starts(&rig)[0].contains("--strict-mcp-config"), "{:?}", starts(&rig));
    *slot.write().unwrap() = Some(Arc::new(StrictFor));
    // one at a time: the stand-in writes its line when its process starts, so the order of the lines is the order of the starts
    start_agent(&rig, "strict", Some("a-strict"));
    started(2);
    start_agent(&rig, "loose", Some("a-loose"));
    started(3);
    start_agent(&rig, "plain", None);
    started(4);
    let lines = starts(&rig);
    assert!(lines[1].contains("--strict-mcp-config") && lines[1].contains("--mcp-config "), "{}", lines[1]);
    assert!(!lines[2].contains("--strict-mcp-config") && lines[2].contains("--mcp-config "), "{}", lines[2]);
    assert!(!lines[3].contains("--strict-mcp-config") && !lines[3].contains("--mcp-config"), "a session that is not an agent has neither: {}", lines[3]);
}
