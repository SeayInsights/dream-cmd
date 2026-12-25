// The connections of the owner (ADR 0023): kept in `connections.db`, a file of Dream Command's own. Everything here runs
// against a real file and a second handle to it. What an agent is offered is a question of the store, so it is asked here.

mod support;

use std::path::PathBuf;

use dream_command_lib::agents::AgentStore;
use dream_command_lib::connections::{tool_hash, ConnectionError, ConnectionKind, ConnectionStore, NewConnection, SecretPlace, Tool, ToolStatus, APPLICATION_ID};
use rusqlite::Connection;
use serde_json::json;
use support::Dir;

fn file(dir: &Dir) -> PathBuf {
    dir.path().join("connections.db")
}

fn place(name: &str, reference: &str) -> SecretPlace {
    SecretPlace { name: name.to_string(), reference: reference.to_string() }
}

fn stdio(name: &str) -> NewConnection {
    NewConnection { name: name.to_string(), kind: ConnectionKind::McpStdio, address: vec!["npx".to_string(), "-y".to_string(), "some-server".to_string()], secrets: vec![place("NOTION_TOKEN", "keychain:notion")] }
}

fn http(name: &str) -> NewConnection {
    NewConnection { name: name.to_string(), kind: ConnectionKind::McpHttp, address: vec!["https://example.test/mcp".to_string()], secrets: vec![place("Authorization", "keychain:example")] }
}

fn tool(name: &str, description: &str, schema: serde_json::Value) -> Tool {
    Tool { name: name.to_string(), description: description.to_string(), input_schema: schema }
}

fn names(store: &ConnectionStore, agent: &str) -> Vec<String> {
    store.offered(agent).unwrap().into_iter().map(|o| format!("{}__{}", o.connection_name, o.tool.name)).collect()
}

fn invalid<T>(r: Result<T, ConnectionError>) -> bool {
    matches!(r, Err(ConnectionError::Invalid(_)))
}

fn count(path: &PathBuf, table: &str) -> i64 {
    Connection::open(path).unwrap().query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0)).unwrap()
}

#[test]
fn a_connection_is_stored_read_back_and_removed_with_what_hangs_on_it() {
    let dir = Dir::new();
    let mut store = ConnectionStore::open(&file(&dir)).unwrap();
    let notion = store.create(&stdio("notion")).unwrap();
    let remote = store.create(&http("remote-1")).unwrap();

    assert_eq!((notion.name.as_str(), notion.kind, notion.address.clone()), ("notion", ConnectionKind::McpStdio, vec!["npx".to_string(), "-y".to_string(), "some-server".to_string()]));
    assert_eq!(notion.secrets, vec![place("NOTION_TOKEN", "keychain:notion")], "the store holds the reference as given and nothing else");
    assert_eq!(remote.kind, ConnectionKind::McpHttp);
    assert_ne!(notion.id, remote.id);
    assert_eq!(store.list().unwrap(), vec![notion.clone(), remote.clone()], "in the order they were made");
    assert_eq!(store.get(&notion.id).unwrap(), Some(notion.clone()));
    assert_eq!(store.get("nothing").unwrap(), None);

    // a name is taken whatever its case, because it becomes the front of a tool's name
    assert_eq!(store.create(&stdio("Notion")).err(), Some(ConnectionError::NameTaken("Notion".to_string())));

    drop(store);
    let mut again = ConnectionStore::open(&file(&dir)).unwrap();
    assert_eq!(again.list().unwrap(), vec![notion.clone(), remote.clone()], "what was written is there when the file is opened again");

    // removing a connection takes its tools and the allowed rows with it
    again.replace_tools(&notion.id, &[tool("search", "finds pages", json!({}))]).unwrap();
    again.allow("agent-1", &notion.id, "search").unwrap();
    again.remove(&notion.id).unwrap();
    assert_eq!(again.get(&notion.id).unwrap(), None);
    assert_eq!((count(&file(&dir), "tools"), count(&file(&dir), "allowed")), (0, 0));
    assert_eq!(again.remove(&notion.id).err(), Some(ConnectionError::NotFound(notion.id.clone())));
    assert_eq!(again.list().unwrap(), vec![remote]);
}

#[test]
fn a_name_an_address_a_secret_place_or_a_tool_that_is_not_allowed_is_refused_and_nothing_is_stored() {
    let dir = Dir::new();
    let mut store = ConnectionStore::open(&file(&dir)).unwrap();

    // a name is letters, digits and -, up to 32: it is part of a tool's name and `__` splits the two
    for bad in ["", "has space", "under_score", "a__b", "é", &"a".repeat(33)] {
        assert!(invalid(store.create(&stdio(bad))), "{bad:?}");
    }
    store.create(&stdio(&"a".repeat(32))).unwrap();
    store.create(&stdio("A-1-b")).unwrap();

    let mut wrong = vec![];
    let mut push = |f: &dyn Fn(&mut NewConnection)| {
        let mut c = stdio("other");
        f(&mut c);
        wrong.push(c);
    };
    push(&|c| c.address = vec![]);
    push(&|c| c.address = vec![String::new()]);
    push(&|c| c.address = vec!["npx\n-y".to_string()]);
    push(&|c| {
        c.kind = ConnectionKind::McpHttp;
        c.address = vec!["ftp://example.test/mcp".to_string()];
    });
    push(&|c| {
        c.kind = ConnectionKind::McpHttp;
        c.address = vec!["https://example.test/mcp".to_string(), "extra".to_string()];
    });
    // a credential in the address is a second place for a secret, and the store keeps the address in clear (review of work order B, round 1)
    for url in ["https://user:pw@example.test/mcp", "http://user@example.test/mcp", "https://example.test/mcp?api_key=abc", "https://example.test/mcp?x=1&access_token=abc"] {
        push(&|c| {
            c.kind = ConnectionKind::McpHttp;
            c.address = vec![url.to_string()];
        });
    }
    push(&|c| c.secrets = vec![place("BAD NAME", "keychain:x")]);
    push(&|c| c.secrets = vec![place("TOKEN", "")]);
    push(&|c| c.secrets = vec![place("TOKEN", "no-scheme")]);
    push(&|c| c.secrets = vec![place("TOKEN", "keychain:")]);
    push(&|c| c.secrets = vec![place("TOKEN", "keychain:a\nb")]);
    push(&|c| c.secrets = vec![place("TOKEN", &format!("keychain:{}", "x".repeat(600)))]);
    push(&|c| c.secrets = vec![place("TOKEN", "keychain:a"), place("TOKEN", "keychain:b")]);
    push(&|c| c.secrets = vec![place("TOKEN", "env:EXAMPLE_TOKEN")]);
    for c in &wrong {
        assert!(invalid(store.create(c)), "{c:?}");
    }
    assert_eq!(store.list().unwrap().len(), 2, "only the two that were allowed");

    let id = store.list().unwrap()[0].id.clone();
    assert!(invalid(store.replace_tools(&id, &[tool("", "empty name", json!({}))])));
    assert!(invalid(store.replace_tools(&id, &[tool("a", &"d".repeat(33 * 1024), json!({}))])));
    assert!(invalid(store.replace_tools(&id, &[tool("a", "x", json!({})), tool("a", "same name twice", json!({}))])));
    assert_eq!(store.tools(&id).unwrap(), vec![], "a list that is refused stores nothing");
}

#[test]
fn only_the_tools_an_agent_was_allowed_are_offered_and_a_tool_that_changed_is_not() {
    let dir = Dir::new();
    let mut store = ConnectionStore::open(&file(&dir)).unwrap();
    let c = store.create(&stdio("notion")).unwrap();
    let search = tool("search", "finds pages", json!({"type": "object", "properties": {"q": {"type": "string"}}}));
    let create = tool("create", "makes a page", json!({"type": "object"}));
    store.replace_tools(&c.id, &[search.clone(), create.clone()]).unwrap();

    // nothing is allowed by default
    assert_eq!(names(&store, "a1"), Vec::<String>::new());
    store.allow("a1", &c.id, "search").unwrap();
    assert_eq!(names(&store, "a1"), vec!["notion__search"]);
    assert_eq!(names(&store, "a2"), Vec::<String>::new(), "another agent is not given it");
    assert_eq!(store.allow("a1", &c.id, "nothing").err(), Some(ConnectionError::NotFound("nothing".to_string())), "only a tool the connection listed can be allowed");

    // a new tool of the connection is never allowed by default
    let delete = tool("delete", "removes a page", json!({}));
    store.replace_tools(&c.id, &[search.clone(), create.clone(), delete.clone()]).unwrap();
    assert_eq!(names(&store, "a1"), vec!["notion__search"]);
    let states = |store: &ConnectionStore| store.tool_states("a1", &c.id).unwrap().into_iter().map(|s| (s.tool.name, s.status)).collect::<Vec<_>>();
    assert_eq!(states(&store), vec![("create".to_string(), ToolStatus::New), ("delete".to_string(), ToolStatus::New), ("search".to_string(), ToolStatus::Allowed)]);

    // the order of an object's keys is not a change; a word of the description or a field of the schema is
    let reordered = tool("search", "finds pages", json!({"properties": {"q": {"type": "string"}}, "type": "object"}));
    assert_eq!(tool_hash(&search), tool_hash(&reordered));
    store.replace_tools(&c.id, &[reordered, create.clone(), delete.clone()]).unwrap();
    assert_eq!(names(&store, "a1"), vec!["notion__search"]);

    for changed in [tool("search", "finds pages and files", search.input_schema.clone()), tool("search", "finds pages and files", json!({"type": "object", "properties": {"q": {"type": "number"}}}))] {
        store.replace_tools(&c.id, &[changed.clone(), create.clone(), delete.clone()]).unwrap();
        assert_eq!(names(&store, "a1"), Vec::<String>::new(), "a changed tool is not offered");
        assert!(states(&store).contains(&("search".to_string(), ToolStatus::Changed)));
        store.allow("a1", &c.id, "search").unwrap();
        assert_eq!(names(&store, "a1"), vec!["notion__search"], "offered again once the owner allows it again");
    }

    // a tool that is no longer listed is not offered, and taking an allowance back removes it
    store.replace_tools(&c.id, &[create.clone()]).unwrap();
    assert_eq!(names(&store, "a1"), Vec::<String>::new());
    store.replace_tools(&c.id, &[tool("search", "finds pages and files", search.input_schema.clone()), create]).unwrap();
    store.allow("a1", &c.id, "search").unwrap();
    store.disallow("a1", &c.id, "search").unwrap();
    assert_eq!(names(&store, "a1"), Vec::<String>::new());
}

#[test]
fn a_list_that_is_refused_leaves_the_stored_list_as_it_was() {
    let dir = Dir::new();
    let mut store = ConnectionStore::open(&file(&dir)).unwrap();
    let c = store.create(&stdio("notion")).unwrap();
    let kept = [tool("search", "finds pages", json!({})), tool("create", "makes a page", json!({}))];
    store.replace_tools(&c.id, &kept).unwrap();
    let before = store.tools(&c.id).unwrap();
    assert_eq!(before.len(), 2);

    assert!(store.replace_tools(&c.id, &[tool("only", "one", json!({})), tool("only", "twice", json!({}))]).is_err());
    assert_eq!(store.tools(&c.id).unwrap(), before, "the refused list did not empty or replace the stored one");
    assert_eq!(store.replace_tools("nothing", &kept).err(), Some(ConnectionError::NotFound("nothing".to_string())));
}

#[test]
fn strict_mode_is_off_until_it_is_turned_on_for_an_agent_and_it_is_the_agents_own() {
    let dir = Dir::new();
    let mut store = ConnectionStore::open(&file(&dir)).unwrap();
    assert!(!store.strict("a1").unwrap(), "off by default");
    store.set_strict("a1", true).unwrap();
    assert!(store.strict("a1").unwrap());
    assert!(!store.strict("a2").unwrap());
    drop(store);
    let mut again = ConnectionStore::open(&file(&dir)).unwrap();
    assert!(again.strict("a1").unwrap(), "kept when the file is opened again");
    again.set_strict("a1", false).unwrap();
    assert!(!again.strict("a1").unwrap());
}

#[test]
fn what_belongs_to_an_agent_that_is_gone_is_deleted_by_prune_and_the_others_are_kept() {
    let dir = Dir::new();
    let mut store = ConnectionStore::open(&file(&dir)).unwrap();
    let c = store.create(&stdio("notion")).unwrap();
    store.replace_tools(&c.id, &[tool("search", "finds pages", json!({}))]).unwrap();
    for agent in ["kept", "gone"] {
        store.allow(agent, &c.id, "search").unwrap();
        store.set_strict(agent, true).unwrap();
    }
    store.set_strict("strict-only", true).unwrap(); // an agent that has a switch and no allowed tool is gone too
    assert_eq!((count(&file(&dir), "allowed"), count(&file(&dir), "strict_mode")), (2, 3));
    assert_eq!(store.prune(&["kept".to_string()]).unwrap(), 3, "the allowed row and the strict switch of the agent that is gone, and the switch of the other");
    assert_eq!((count(&file(&dir), "allowed"), count(&file(&dir), "strict_mode")), (1, 1));
    assert_eq!(names(&store, "kept"), vec!["notion__search"]);
    assert!(store.strict("kept").unwrap());
    assert_eq!(names(&store, "gone"), Vec::<String>::new());
    assert_eq!(store.prune(&["kept".to_string()]).unwrap(), 0, "nothing more to take");
}

#[test]
fn the_file_is_marked_as_ours_and_is_not_taken_for_another_nor_another_for_it() {
    let dir = Dir::new();
    let path = file(&dir);
    let store = ConnectionStore::open(&path).unwrap();
    assert_eq!(store.settings().unwrap(), ("wal".to_string(), 2, 1), "write-ahead log, every commit synced, links checked by the file");
    drop(store);
    let (application, layout): (i64, i64) = Connection::open(&path).unwrap().query_row("SELECT a.application_id, u.user_version FROM pragma_application_id a, pragma_user_version u", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    assert_eq!((application, layout), (APPLICATION_ID, 1));

    // a connections file is not an agents file, and an agents file is not a connections file
    assert!(AgentStore::open(&path).is_err());
    let agents = dir.path().join("agents.db");
    drop(AgentStore::open(&agents).unwrap());
    assert!(matches!(ConnectionStore::open(&agents), Err(ConnectionError::NotAConnectionsFile(_))));

    // a file made by something else is left as it was
    let foreign = dir.path().join("foreign.db");
    Connection::open(&foreign).unwrap().execute_batch("CREATE TABLE notes (x TEXT)").unwrap();
    assert!(matches!(ConnectionStore::open(&foreign), Err(ConnectionError::NotAConnectionsFile(_))));
    assert_eq!(count(&foreign, "sqlite_master"), 1);

    // a newer layout of ours is not ours to write to
    let newer = dir.path().join("newer.db");
    Connection::open(&newer).unwrap().execute_batch(&format!("PRAGMA application_id = {APPLICATION_ID}; PRAGMA user_version = 99")).unwrap();
    assert_eq!(ConnectionStore::open(&newer).err(), Some(ConnectionError::UnsupportedLayout { found: 99, supported: 1 }));
}

#[test]
fn an_agents_first_use_of_a_connection_is_kept_for_that_agent_and_connection_and_goes_with_either() {
    let dir = Dir::new();
    let mut store = ConnectionStore::open(&file(&dir)).unwrap();
    let notion = store.create(&stdio("notion")).unwrap();
    let mail = store.create(&http("mail")).unwrap();
    assert!(!store.use_approved("boss", &notion.id).unwrap(), "nothing is approved until the owner says so");
    store.approve_use("boss", &notion.id).unwrap();
    store.approve_use("boss", &notion.id).unwrap();
    assert!(store.use_approved("boss", &notion.id).unwrap());
    assert!(!store.use_approved("boss", &mail.id).unwrap(), "another connection of the same agent");
    assert!(!store.use_approved("writer", &notion.id).unwrap(), "another agent on the same connection");
    assert_eq!(count(&file(&dir), "approved_use"), 1);

    // it is in the file, not in the handle
    drop(store);
    let mut store = ConnectionStore::open(&file(&dir)).unwrap();
    assert!(store.use_approved("boss", &notion.id).unwrap());

    // a connection that is removed and made again under the same name is a new connection and is asked again
    store.remove(&notion.id).unwrap();
    let again = store.create(&stdio("notion")).unwrap();
    assert!(!store.use_approved("boss", &again.id).unwrap());
    assert_eq!(count(&file(&dir), "approved_use"), 0);

    // an agent that is gone takes it with it
    store.approve_use("gone", &mail.id).unwrap();
    store.approve_use("boss", &mail.id).unwrap();
    assert_eq!(store.prune(&["boss".to_string()]).unwrap(), 1);
    assert!(!store.use_approved("gone", &mail.id).unwrap());
    assert!(store.use_approved("boss", &mail.id).unwrap());

    assert!(matches!(store.approve_use("boss", "no-such-connection"), Err(ConnectionError::NotFound(_))));
    assert!(invalid(store.approve_use("", &mail.id)));
}
