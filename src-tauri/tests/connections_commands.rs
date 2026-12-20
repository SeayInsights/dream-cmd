// What the owner's panel can ask of the connections (ADR 0023): add and remove a connection, refresh it to see its tools, allow
// a tool to an agent, turn an agent's strict mode on, and put a secret in the operating system's store. These run the work behind
// the Tauri commands (`ConnectionsApi`), not the window. What hurts if it is wrong: a tool allowed to an agent that is not there
// (or when the agents file cannot be read, so nobody can say whether it is), what belongs to a deleted agent left behind, a
// secret's value in anything the window is told.

mod support;

use std::sync::{Arc, Mutex};

use dream_command_lib::commands::connections::{AgentIds, CommandError, ConnectionsApi};
use dream_command_lib::connections::{KeychainProvider, SecretPlace, ToolStatus};
use support::Dir;

const VALUE: &str = "tok-s3cret-9f3a";

struct Rig {
    api: ConnectionsApi,
    live: Arc<Mutex<Result<Vec<String>, String>>>,
    _dir: Dir,
}

fn rig(agents: &[&str]) -> Rig {
    let dir = Dir::new();
    let live = Arc::new(Mutex::new(Ok(agents.iter().map(|a| a.to_string()).collect::<Vec<_>>())));
    let reader: AgentIds = {
        let live = live.clone();
        Arc::new(move || live.lock().unwrap().clone())
    };
    let keychain = Arc::new(KeychainProvider::in_store(keyring_core::mock::Store::new().expect("a mock store")));
    let api = ConnectionsApi::open(dir.path(), keychain, reader).expect("the connections file opens");
    Rig { api, live, _dir: dir }
}

fn code<T>(result: Result<T, CommandError>) -> String {
    match result {
        Ok(_) => panic!("this should have been refused"),
        Err(e) => e.code,
    }
}

fn stand_in(rig: &Rig, name: &str) -> String {
    rig.api.add(name, "mcp-stdio", vec![support::fake_mcp_server()], vec![]).unwrap().id
}

fn statuses(rig: &Rig, agent: &str, connection: &str) -> Vec<ToolStatus> {
    rig.api.tools(agent, connection).unwrap().into_iter().map(|t| t.status).collect()
}

#[test]
fn a_connection_is_added_listed_and_removed_and_a_kind_that_is_not_known_is_refused() {
    let rig = rig(&[]);
    let place = SecretPlace { name: "TOKEN".to_string(), reference: "keychain:notion".to_string() };
    let made = rig.api.add("notion", "mcp-http", vec!["https://example.test/mcp".to_string()], vec![place]).unwrap();
    assert_eq!(rig.api.list().unwrap(), vec![made.clone()]);

    let bad = rig.api.add("other", "ftp", vec!["x".to_string()], vec![]).unwrap_err();
    assert_eq!(bad.code, "invalid");
    assert!(bad.message.contains("mcp-stdio") && bad.message.contains("mcp-http"), "the kinds there are are named: {}", bad.message);
    assert_eq!(code(rig.api.add("NOTION", "mcp-stdio", vec!["x".to_string()], vec![])), "name_taken");

    rig.api.remove(&made.id).unwrap();
    assert!(rig.api.list().unwrap().is_empty());
    assert_eq!(code(rig.api.remove(&made.id)), "not_found");
}

#[test]
fn a_refresh_shows_the_connections_tools_and_one_that_cannot_start_says_why() {
    let rig = rig(&[]);
    let id = stand_in(&rig, "stand-in");
    let names: Vec<String> = rig.api.refresh(&id).unwrap().into_iter().map(|t| t.tool.name).collect();
    assert!(names.contains(&"echo".to_string()) && names.contains(&"env".to_string()), "{names:?}");

    let broken = rig.api.add("broken", "mcp-stdio", vec!["no-such-program-dc-test".to_string()], vec![]).unwrap().id;
    let why = rig.api.refresh(&broken).unwrap_err();
    assert_eq!(why.code, "connection_unavailable");
    assert!(!why.message.is_empty());
    assert!(rig.api.tools("a", &broken).unwrap().is_empty(), "nothing was listed");
    assert_eq!(code(rig.api.refresh("nobody")), "not_found");
}

#[test]
fn a_tool_is_allowed_only_to_an_agent_that_is_there_and_never_when_the_agents_cannot_be_read() {
    let rig = rig(&["a"]);
    let id = stand_in(&rig, "stand-in");
    rig.api.refresh(&id).unwrap();

    assert_eq!(code(rig.api.allow("ghost", &id, "echo")), "unknown_agent");
    assert_eq!(code(rig.api.set_strict("ghost", true)), "unknown_agent");
    assert!(statuses(&rig, "ghost", &id).iter().all(|s| *s == ToolStatus::New), "nothing was written");

    *rig.live.lock().unwrap() = Err("agents.db is locked".to_string());
    let why = rig.api.allow("a", &id, "echo").unwrap_err();
    assert_eq!(why.code, "agents_unavailable");
    assert!(why.message.contains("agents.db is locked"));
    assert_eq!(code(rig.api.set_strict("a", true)), "agents_unavailable");
    assert!(!rig.api.strict("a").unwrap() && statuses(&rig, "a", &id).iter().all(|s| *s == ToolStatus::New));

    *rig.live.lock().unwrap() = Ok(vec!["a".to_string()]);
    rig.api.allow("a", &id, "echo").unwrap();
    assert!(statuses(&rig, "a", &id).contains(&ToolStatus::Allowed));
    rig.api.disallow("a", &id, "echo").unwrap();
    assert!(statuses(&rig, "a", &id).iter().all(|s| *s == ToolStatus::New));
    assert_eq!(code(rig.api.allow("a", "nobody", "echo")), "not_found");
}

#[test]
fn a_write_prunes_what_belongs_to_agents_that_are_gone() {
    let rig = rig(&["a", "b"]);
    let id = stand_in(&rig, "stand-in");
    rig.api.refresh(&id).unwrap();
    for agent in ["a", "b"] {
        rig.api.allow(agent, &id, "echo").unwrap();
    }
    rig.api.set_strict("b", true).unwrap();

    *rig.live.lock().unwrap() = Ok(vec!["a".to_string()]);
    rig.api.allow("a", &id, "env").unwrap();
    assert!(statuses(&rig, "b", &id).iter().all(|s| *s == ToolStatus::New), "b's allowed tools went with b");
    assert!(!rig.api.strict("b").unwrap(), "and so did its strict switch");
    assert!(statuses(&rig, "a", &id).iter().filter(|s| **s == ToolStatus::Allowed).count() == 2, "a's are kept");
}

#[test]
fn a_secret_is_stored_found_and_removed_and_its_value_is_in_nothing_the_window_is_told() {
    let rig = rig(&[]);
    rig.api.secret_set("notion", VALUE).unwrap();
    assert!(rig.api.secret_exists("keychain:notion").unwrap());
    assert!(!rig.api.secret_exists("keychain:other").unwrap());
    assert!(!rig.api.secret_exists("env:DC_COMMANDS_TEST_SURELY_UNSET").unwrap());
    rig.api.secret_remove("notion").unwrap();
    assert!(!rig.api.secret_exists("keychain:notion").unwrap());

    for refused in [rig.api.secret_set("not a name!", VALUE), rig.api.secret_set("notion", "")] {
        let e = refused.unwrap_err();
        assert!(!format!("{e:?} {}", e.message).contains(VALUE), "the value is not repeated: {e:?}");
    }
    assert_eq!(code(rig.api.secret_exists("nonsense")), "invalid");
    assert_eq!(code(rig.api.secret_set("not a name!", VALUE)), "invalid", "a name the store does not take is the owner's to change");
    assert_eq!(code(rig.api.secret_set("notion", "")), "credential_unavailable");
}
