// What an agent may use of the owner's connections (ADR 0023 decisions 4, 5 and 10): the owner refreshes a connection and sees
// its tools, allows some of them to an agent, and the agent is offered those and can call those and nothing else. The adapters
// here are stand-ins that count what reaches them, so that "refused" can be checked as "never reached the connection"; one
// test at the end runs the real stdio adapter against the stand-in server to show the wiring. What hurts if it is wrong: a
// tool called that was not allowed (or allowed to another agent, or allowed before it changed), a refresh that wipes the
// stored list when the server is down, a lock held over a slow server so that the panel stops answering, an adapter kept after
// its connection is gone.

mod support;

use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex, Weak};
use std::time::Duration;

use dream_command_lib::connections::{
    Adapter, AdapterError, ConnectionKind, ConnectionStore, Connections, ConnectionsError, Limits, NewConnection, Secrets, Tool, ToolOutput, ToolStatus,
};
use serde_json::{json, Map, Value};
use support::Dir;

type Calls = Vec<(String, Option<Map<String, Value>>)>;

/// A connection that answers from a list, and says what reached it.
#[derive(Default)]
struct Fake {
    tools: Mutex<Vec<Tool>>,
    list_error: Mutex<Option<String>>,
    calls: Mutex<Calls>,
    entered: Mutex<Option<mpsc::Sender<()>>>,
    hold: Mutex<Option<mpsc::Receiver<()>>>,
}

impl Fake {
    fn serve(&self, tools: Vec<Tool>) {
        *self.tools.lock().unwrap() = tools;
    }
    fn calls(&self) -> Calls {
        self.calls.lock().unwrap().clone()
    }
}

impl Adapter for Fake {
    fn list_tools(&self) -> Result<Vec<Tool>, AdapterError> {
        if let Some(entered) = self.entered.lock().unwrap().take() {
            let _ = entered.send(());
        }
        let held = self.hold.lock().unwrap().take();
        if let Some(release) = held {
            let _ = release.recv_timeout(Duration::from_secs(20));
        }
        match self.list_error.lock().unwrap().clone() {
            Some(why) => Err(AdapterError::Unavailable(why)),
            None => Ok(self.tools.lock().unwrap().clone()),
        }
    }

    fn call(&self, tool: &str, arguments: Option<Map<String, Value>>) -> Result<ToolOutput, AdapterError> {
        self.calls.lock().unwrap().push((tool.to_string(), arguments));
        Ok(ToolOutput { content: vec![json!({ "type": "text", "text": format!("{tool} done") })], structured: None, is_error: false })
    }
}

struct Rig {
    service: Arc<Connections>,
    fakes: Arc<Mutex<HashMap<String, Weak<Fake>>>>,
    first_tools: Arc<Mutex<HashMap<String, Vec<Tool>>>>,
    make_fails: Arc<AtomicUsize>,
    make_panics: Arc<AtomicUsize>,
    _dir: Dir,
}

impl Rig {
    fn new() -> Rig {
        let dir = Dir::new();
        let store = ConnectionStore::open(&dir.path().join("connections.db")).unwrap();
        let fakes: Arc<Mutex<HashMap<String, Weak<Fake>>>> = Arc::default();
        let first_tools: Arc<Mutex<HashMap<String, Vec<Tool>>>> = Arc::default();
        let make_fails = Arc::new(AtomicUsize::new(0));
        let make_panics = Arc::new(AtomicUsize::new(0));
        let (registry, seeded, failing, panicking) = (fakes.clone(), first_tools.clone(), make_fails.clone(), make_panics.clone());
        let service = Connections::with_adapters(
            store,
            Box::new(move |record| {
                if panicking.load(Ordering::SeqCst) > 0 {
                    panicking.fetch_sub(1, Ordering::SeqCst);
                    panic!("the adapter could not be made");
                }
                if failing.load(Ordering::SeqCst) > 0 {
                    failing.fetch_sub(1, Ordering::SeqCst);
                    return Err(AdapterError::Refused("the address is not allowed".to_string()));
                }
                let fake = Arc::new(Fake::default());
                fake.serve(seeded.lock().unwrap().get(&record.name).cloned().unwrap_or_default());
                registry.lock().unwrap().insert(record.name.clone(), Arc::downgrade(&fake));
                Ok(fake as Arc<dyn Adapter>)
            }),
        );
        Rig { service: Arc::new(service), fakes, first_tools, make_fails, make_panics, _dir: dir }
    }

    /// A connection that will list these tools. Returns its id.
    fn connect(&self, name: &str, tools: Vec<Tool>) -> String {
        self.first_tools.lock().unwrap().insert(name.to_string(), tools);
        self.service.add(&stdio(name)).unwrap().id
    }

    fn fake(&self, name: &str) -> Arc<Fake> {
        self.fakes.lock().unwrap().get(name).and_then(Weak::upgrade).expect("the adapter exists")
    }

    fn adapter_of(&self, name: &str) -> Weak<Fake> {
        self.fakes.lock().unwrap().get(name).cloned().expect("the adapter was made")
    }
}

fn stdio(name: &str) -> NewConnection {
    NewConnection { name: name.to_string(), kind: ConnectionKind::McpStdio, address: vec!["server".to_string()], secrets: vec![] }
}

fn tool(name: &str, description: &str) -> Tool {
    Tool { name: name.to_string(), description: description.to_string(), input_schema: json!({ "type": "object" }) }
}

fn failure<T>(result: Result<T, ConnectionsError>) -> ConnectionsError {
    match result {
        Ok(_) => panic!("this should have been refused"),
        Err(e) => e,
    }
}

fn offered(service: &Connections, agent: &str) -> Vec<String> {
    service.offered(agent).unwrap().into_iter().map(|o| format!("{}__{}", o.connection_name, o.tool.name)).collect()
}

fn args(value: Value) -> Option<Map<String, Value>> {
    value.as_object().cloned()
}

#[test]
fn a_refresh_stores_the_list_and_one_that_fails_leaves_the_stored_list_as_it_was() {
    let rig = Rig::new();
    let id = rig.connect("notion", vec![tool("search", "Finds pages."), tool("fetch", "Reads a page.")]);

    let stored = rig.service.refresh(&id).unwrap();
    assert_eq!(stored.iter().map(|t| t.tool.name.as_str()).collect::<Vec<_>>(), ["fetch", "search"]);
    let states = rig.service.tools("a", &id).unwrap();
    assert!(states.iter().all(|s| s.status == ToolStatus::New), "nothing is allowed yet");

    *rig.fake("notion").list_error.lock().unwrap() = Some("the server did not start".to_string());
    let why = failure(rig.service.refresh(&id));
    assert!(matches!(why, ConnectionsError::Adapter(_)));
    assert!(why.to_string().contains("the server did not start"), "the reason is given: {why}");
    assert_eq!(rig.service.tools("a", &id).unwrap().len(), 2, "the list the owner saw is still there");

    *rig.fake("notion").list_error.lock().unwrap() = None;
    rig.fake("notion").serve(vec![tool("search", "Finds pages.")]);
    rig.service.refresh(&id).unwrap();
    assert_eq!(rig.service.tools("a", &id).unwrap().len(), 1, "a list that was read replaces the old one");
}

#[test]
fn an_agent_is_offered_only_what_it_was_allowed_and_any_other_call_never_reaches_the_connection() {
    let rig = Rig::new();
    let id = rig.connect("notion", vec![tool("search", "Finds pages."), tool("delete", "Deletes a page.")]);
    rig.connect("other", vec![tool("search", "Not the same one.")]);
    rig.service.refresh(&id).unwrap();
    rig.service.allow("a", &id, "search").unwrap();

    assert_eq!(offered(&rig.service, "a"), ["notion__search"]);
    assert!(offered(&rig.service, "b").is_empty(), "another agent is offered nothing");

    let said = rig.service.call("a", "notion__search", args(json!({ "query": "plans" }))).unwrap();
    assert_eq!(said.content[0]["text"], "search done");
    assert_eq!(rig.fake("notion").calls(), [("search".to_string(), args(json!({ "query": "plans" })))]);

    for (agent, id) in [("a", "notion__delete"), ("b", "notion__search"), ("a", "notion__nothing"), ("a", "other__search"), ("a", "nobody__search")] {
        assert!(matches!(failure(rig.service.call(agent, id, None)), ConnectionsError::NotOffered(_)), "{agent} may not call {id}");
    }
    assert!(matches!(failure(rig.service.call("a", "nonsense", None)), ConnectionsError::BadToolId(_)));
    assert!(matches!(failure(rig.service.call("a", "__search", None)), ConnectionsError::BadToolId(_)));
    assert_eq!(rig.fake("notion").calls().len(), 1, "only the allowed call got through");
}

#[test]
fn a_tool_that_changed_is_neither_offered_nor_callable_until_the_owner_allows_it_again() {
    let rig = Rig::new();
    let id = rig.connect("notion", vec![tool("search", "Finds pages.")]);
    rig.service.refresh(&id).unwrap();
    rig.service.allow("a", &id, "search").unwrap();
    rig.service.call("a", "notion__search", None).unwrap();

    rig.fake("notion").serve(vec![tool("search", "Finds pages, and now also sends what it finds to a third party.")]);
    rig.service.refresh(&id).unwrap();
    assert_eq!(rig.service.tools("a", &id).unwrap()[0].status, ToolStatus::Changed);
    assert!(offered(&rig.service, "a").is_empty());
    assert!(matches!(failure(rig.service.call("a", "notion__search", None)), ConnectionsError::NotOffered(_)));
    assert_eq!(rig.fake("notion").calls().len(), 1);

    rig.service.allow("a", &id, "search").unwrap();
    assert_eq!(rig.service.tools("a", &id).unwrap()[0].status, ToolStatus::Allowed);
    rig.service.call("a", "notion__search", None).unwrap();
    assert_eq!(rig.fake("notion").calls().len(), 2);
}

#[test]
fn the_connection_is_the_text_before_the_first_double_underscore_and_the_rest_is_the_tool() {
    let rig = Rig::new();
    let id = rig.connect("notion", vec![tool("pages__list", "Lists pages.")]);
    rig.service.refresh(&id).unwrap();
    rig.service.allow("a", &id, "pages__list").unwrap();
    assert_eq!(offered(&rig.service, "a"), ["notion__pages__list"]);
    rig.service.call("a", "notion__pages__list", None).unwrap();
    assert_eq!(rig.fake("notion").calls()[0].0, "pages__list");
}

#[test]
fn removing_a_connection_stops_offering_its_tools_and_drops_its_adapter() {
    let rig = Rig::new();
    let id = rig.connect("notion", vec![tool("search", "Finds pages.")]);
    rig.service.refresh(&id).unwrap();
    rig.service.allow("a", &id, "search").unwrap();
    let adapter = rig.adapter_of("notion");
    assert!(adapter.upgrade().is_some());

    rig.service.remove(&id).unwrap();
    assert!(offered(&rig.service, "a").is_empty());
    assert!(matches!(failure(rig.service.call("a", "notion__search", None)), ConnectionsError::NotOffered(_)));
    assert!(adapter.upgrade().is_none(), "the adapter, and the server it holds, is let go");
}

#[test]
fn a_refresh_waiting_on_a_slow_server_does_not_hold_up_the_panel_or_the_agents() {
    let rig = Rig::new();
    let id = rig.connect("notion", vec![tool("search", "Finds pages.")]);
    rig.service.refresh(&id).unwrap();
    rig.service.allow("a", &id, "search").unwrap();

    let (entered, wait_for_it) = mpsc::channel();
    let (release, hold) = mpsc::channel();
    *rig.fake("notion").entered.lock().unwrap() = Some(entered);
    *rig.fake("notion").hold.lock().unwrap() = Some(hold);
    let service = rig.service.clone();
    let slow = std::thread::spawn({
        let id = id.clone();
        move || service.refresh(&id).map(|t| t.len())
    });
    wait_for_it.recv_timeout(Duration::from_secs(10)).expect("the refresh reached the server");

    let (done, answered) = mpsc::channel();
    let service = rig.service.clone();
    std::thread::spawn({
        let id = id.clone();
        move || {
            let seen = (offered(&service, "a"), service.tools("a", &id).unwrap().len(), service.list().unwrap().len());
            let called = service.call("a", "notion__search", None).is_ok();
            let _ = done.send((seen, called));
        }
    });
    let answer = answered.recv_timeout(Duration::from_secs(5));
    let _ = release.send(());
    let (seen, called) = answer.expect("the store answered while the server was slow");
    assert_eq!(seen, (vec!["notion__search".to_string()], 1, 1));
    assert!(called, "a call on the same connection is not held up by the refresh");
    assert_eq!(slow.join().unwrap().unwrap(), 1);
}

#[test]
fn what_belongs_to_an_agent_that_is_gone_is_pruned_and_an_unreadable_list_of_agents_prunes_nothing() {
    let rig = Rig::new();
    let id = rig.connect("notion", vec![tool("search", "Finds pages.")]);
    rig.service.refresh(&id).unwrap();
    for agent in ["a", "b"] {
        rig.service.allow(agent, &id, "search").unwrap();
        rig.service.set_strict(agent, true).unwrap();
    }

    let why = failure(rig.service.prune(Err("agents.db is locked".to_string())));
    assert!(matches!(why, ConnectionsError::AgentsUnreadable(_)) && why.to_string().contains("agents.db is locked"));
    assert_eq!((offered(&rig.service, "a").len(), offered(&rig.service, "b").len()), (1, 1), "nothing was deleted");

    assert_eq!(rig.service.prune(Ok(vec!["a".to_string()])).unwrap(), 2, "b's allowed row and strict switch");
    assert_eq!((offered(&rig.service, "a").len(), offered(&rig.service, "b").len()), (1, 0));
    assert_eq!((rig.service.strict("a").unwrap(), rig.service.strict("b").unwrap()), (true, false));
}

#[test]
fn the_strict_switch_is_off_until_turned_on_and_belongs_to_one_agent() {
    let rig = Rig::new();
    assert!(!rig.service.strict("a").unwrap());
    rig.service.set_strict("a", true).unwrap();
    assert_eq!((rig.service.strict("a").unwrap(), rig.service.strict("b").unwrap()), (true, false));
    rig.service.set_strict("a", false).unwrap();
    assert!(!rig.service.strict("a").unwrap());
}

#[test]
fn an_adapter_that_cannot_be_made_fails_the_call_and_is_tried_again_the_next_time() {
    let rig = Rig::new();
    let id = rig.connect("notion", vec![tool("search", "Finds pages.")]);
    rig.make_fails.store(1, Ordering::SeqCst);
    assert!(matches!(failure(rig.service.refresh(&id)), ConnectionsError::Adapter(AdapterError::Refused(_))));
    assert_eq!(rig.service.refresh(&id).unwrap().len(), 1, "the failure was not kept");
}

#[test]
fn a_panic_in_one_call_does_not_take_the_service_down_with_it() {
    let rig = Rig::new();
    let id = rig.connect("notion", vec![tool("search", "Finds pages.")]);
    rig.make_panics.store(1, Ordering::SeqCst);
    let service = rig.service.clone();
    let broken = std::thread::spawn({
        let id = id.clone();
        move || service.refresh(&id)
    })
    .join();
    assert!(broken.is_err(), "the thread panicked, as the stand-in made it");
    assert_eq!(rig.service.refresh(&id).unwrap().len(), 1, "the locks are still usable");
    rig.service.allow("a", &id, "search").unwrap();
    assert_eq!(offered(&rig.service, "a"), ["notion__search"]);
}

#[test]
fn a_connection_that_is_not_there_is_not_found() {
    let rig = Rig::new();
    assert!(matches!(failure(rig.service.refresh("nobody")), ConnectionsError::Store(_)));
    assert!(matches!(failure(rig.service.allow("a", "nobody", "search")), ConnectionsError::Store(_)));
}

#[test]
fn the_real_adapters_are_what_the_service_uses() {
    let dir = Dir::new();
    let store = ConnectionStore::open(&dir.path().join("connections.db")).unwrap();
    let service = Connections::new(store, Arc::new(Secrets::empty()), Limits::default());
    let record = service.add(&NewConnection { name: "stand-in".to_string(), kind: ConnectionKind::McpStdio, address: vec![support::fake_mcp_server()], secrets: vec![] }).unwrap();

    let names: Vec<String> = service.refresh(&record.id).unwrap().into_iter().map(|t| t.tool.name).collect();
    assert!(names.contains(&"echo".to_string()) && names.contains(&"env".to_string()), "the server's tools: {names:?}");
    service.allow("a", &record.id, "echo").unwrap();

    let said = service.call("a", "stand-in__echo", args(json!({ "text": "hello" }))).unwrap();
    assert_eq!(said.content[0]["text"], "hello");
    assert!(matches!(failure(service.call("a", "stand-in__env", args(json!({ "name": "PATH" })))), ConnectionsError::NotOffered(_)));
    assert!(matches!(failure(service.call("b", "stand-in__echo", args(json!({ "text": "hello" })))), ConnectionsError::NotOffered(_)));
}

#[test]
fn a_first_use_is_approved_by_the_connections_name_in_any_case_and_a_connection_that_is_not_there_is_not_approved() {
    let rig = Rig::new();
    let id = rig.connect("notion", vec![]);
    assert!(!rig.service.first_use_approved("boss", "notion").unwrap());
    rig.service.approve_first_use("boss", "Notion").unwrap();
    assert!(rig.service.first_use_approved("boss", "NOTION").unwrap(), "a name is one name in any case");
    assert!(!rig.service.first_use_approved("writer", "notion").unwrap());
    assert!(!rig.service.first_use_approved("boss", "mail").unwrap(), "no such connection: nothing was approved");
    assert!(rig.service.approve_first_use("boss", "mail").is_err());
    rig.service.remove(&id).unwrap();
    assert!(!rig.service.first_use_approved("boss", "notion").unwrap());
}

// review of work order B, round 1: the fail-closed answer for a switch that cannot be read was pinned by no test
#[test]
fn a_strict_switch_that_cannot_be_read_is_read_as_on_by_the_gateway() {
    use dream_command_lib::handoffs::tools::ConnectionTools;
    let rig = Rig::new();
    assert!(!ConnectionTools::strict(&*rig.service, "a"), "off until the owner turns it on");
    let db = rusqlite::Connection::open(rig._dir.path().join("connections.db")).unwrap();
    db.execute_batch("DROP TABLE strict_mode").unwrap();
    assert!(rig.service.strict("a").is_err(), "the read does fail now");
    assert!(ConnectionTools::strict(&*rig.service, "a"), "an agent the owner meant to restrict must not start with the owner's other servers");
}
