// The agents of a project (ADR 0021): kept in `agents.db`, a file of Dream Command's own. Everything here runs against a real
// file, a second connection to it, and two writers on two threads.

mod support;

use std::sync::{Arc, Barrier};

use dream_command_lib::agents::{Agent, APPLICATION_ID, AgentChanges, AgentError, AgentStore, NewAgent};
use rusqlite::Connection;
use support::Dir;

const PROJECT: &str = "C:/work/app";

fn new(project: &str, name: &str, backend: &str, model: Option<&str>) -> NewAgent {
    NewAgent { project: project.to_string(), name: name.to_string(), backend: backend.to_string(), model: model.map(str::to_string), role: String::new() }
}

fn made(store: &mut AgentStore, project: &str, name: &str) -> Agent {
    store.create(&new(project, name, "claude", Some("sonnet"))).unwrap()
}

fn file(dir: &Dir) -> std::path::PathBuf {
    dir.path().join("agents.db")
}

#[test]
fn an_agent_is_stored_per_project_read_back_updated_and_removed() {
    let dir = Dir::new();
    let mut store = AgentStore::open(&file(&dir)).unwrap();
    let writer = store.create(&NewAgent { role: "writes the tests".to_string(), ..new(PROJECT, "writer", "claude", Some("claude-sonnet-5-5")) }).unwrap();
    let reviewer = store.create(&new(PROJECT, "reviewer", "codex", None)).unwrap();
    let elsewhere = made(&mut store, "C:/work/other", "writer");

    assert_eq!(writer.project, PROJECT);
    assert_eq!(writer.backend, "claude");
    assert_eq!(writer.model.as_deref(), Some("claude-sonnet-5-5"));
    assert_eq!(writer.role, "writes the tests");
    assert_eq!(writer.orchestrator_id, None, "a new agent answers to nobody");
    assert_eq!(reviewer.model, None, "no model is the backend's own default, and is stored as none");
    assert_ne!(writer.id, reviewer.id);

    // the list is one project's, in the order the agents were made; the same name in another project is another agent
    assert_eq!(store.list(PROJECT).unwrap(), vec![writer.clone(), reviewer.clone()]);
    assert_eq!(store.list("C:/work/other").unwrap(), vec![elsewhere.clone()]);
    assert_eq!(store.list("C:/work/nothing").unwrap(), vec![]);
    assert_eq!(store.get(&writer.id).unwrap(), Some(writer.clone()));

    // an edit replaces the four fields, keeps the project, and is read back
    let edited = store.update(&writer.id, &AgentChanges { name: "author".to_string(), backend: "codex".to_string(), model: None, role: "writes the code".to_string() }).unwrap();
    assert_eq!((edited.name.as_str(), edited.backend.as_str(), edited.model.clone(), edited.role.as_str()), ("author", "codex", None, "writes the code"));
    assert_eq!(edited.project, PROJECT);
    assert_eq!(store.get(&writer.id).unwrap(), Some(edited.clone()));

    // what was written is there after the file is opened again, by another handle
    drop(store);
    let mut again = AgentStore::open(&file(&dir)).unwrap();
    assert_eq!(again.list(PROJECT).unwrap(), vec![edited.clone(), reviewer.clone()]);

    again.remove(&edited.id).unwrap();
    assert_eq!(again.get(&edited.id).unwrap(), None);
    assert_eq!(again.list(PROJECT).unwrap(), vec![reviewer]);
    assert_eq!(again.list("C:/work/other").unwrap(), vec![elsewhere], "removing one agent leaves another project's alone");
    assert_eq!(again.remove(&edited.id), Err(AgentError::NotFound(edited.id.clone())));
    assert_eq!(again.update("nobody", &AgentChanges { name: "x".into(), backend: "claude".into(), model: None, role: String::new() }), Err(AgentError::NotFound("nobody".to_string())));
}

#[test]
fn a_name_is_taken_within_a_project_and_a_field_that_is_not_allowed_is_refused() {
    let dir = Dir::new();
    let mut store = AgentStore::open(&file(&dir)).unwrap();
    let first = made(&mut store, PROJECT, "writer");
    let second = made(&mut store, PROJECT, "reviewer");

    assert_eq!(store.create(&new(PROJECT, "writer", "claude", None)), Err(AgentError::NameTaken("writer".to_string())));
    let rename = AgentChanges { name: "writer".to_string(), backend: "claude".to_string(), model: None, role: String::new() };
    assert_eq!(store.update(&second.id, &rename), Err(AgentError::NameTaken("writer".to_string())));
    assert_eq!(store.get(&second.id).unwrap().unwrap().name, "reviewer", "the refused edit changed nothing");
    // an edit that keeps the agent's own name is not a clash with itself
    assert!(store.update(&first.id, &rename).is_ok());

    for (name, backend, model) in [
        ("", "claude", None),
        ("bad\nname", "claude", None),
        ("zero\u{200B}width", "claude", None),
        ("a", "", None),
        ("a", "Claude", None),
        ("a", "claude code", None),
        ("a", "claude", Some("")),
        ("a", "claude", Some("--dangerous")),
        ("a", "claude", Some("two words")),
    ] {
        let attempt = store.create(&new(PROJECT, name, backend, model));
        assert!(matches!(attempt, Err(AgentError::Invalid(_))), "{name:?} {backend:?} {model:?} should be refused, got {attempt:?}");
    }
    assert!(matches!(store.create(&new("", "a", "claude", None)), Err(AgentError::Invalid(_))), "an agent needs a project");
    assert_eq!(store.list(PROJECT).unwrap().len(), 2, "no refused agent was stored");
}

#[test]
fn an_orchestrator_is_in_the_same_project_never_itself_never_a_cycle_and_is_not_removed_while_others_answer_to_it() {
    let dir = Dir::new();
    let mut store = AgentStore::open(&file(&dir)).unwrap();
    let lead = made(&mut store, PROJECT, "lead");
    let mid = made(&mut store, PROJECT, "mid");
    let worker = made(&mut store, PROJECT, "worker");
    let stranger = made(&mut store, "C:/work/other", "lead");

    assert_eq!(store.set_orchestrator(&mid.id, Some(&lead.id)).unwrap().orchestrator_id.as_deref(), Some(lead.id.as_str()));
    assert_eq!(store.set_orchestrator(&worker.id, Some(&mid.id)).unwrap().orchestrator_id.as_deref(), Some(mid.id.as_str()));
    assert_eq!(store.get(&worker.id).unwrap().unwrap().orchestrator_id.as_deref(), Some(mid.id.as_str()), "the link is read back");

    // not itself, not an agent of another project, not an agent that does not exist
    for (agent, boss) in [(&lead.id, &lead.id), (&lead.id, &stranger.id), (&lead.id, &"nobody".to_string())] {
        let attempt = store.set_orchestrator(agent, Some(boss));
        assert!(attempt.is_err(), "{agent} -> {boss} should be refused");
    }
    assert!(matches!(store.set_orchestrator(&lead.id, Some(&lead.id)), Err(AgentError::Orchestrator(_))));
    assert!(matches!(store.set_orchestrator(&lead.id, Some(&stranger.id)), Err(AgentError::Orchestrator(_))));
    assert_eq!(store.set_orchestrator(&lead.id, Some("nobody")), Err(AgentError::NotFound("nobody".to_string())));
    assert_eq!(store.set_orchestrator("nobody", None), Err(AgentError::NotFound("nobody".to_string())));

    // a ring of two, and a ring of three, through the chain lead <- mid <- worker
    assert!(matches!(store.set_orchestrator(&mid.id, Some(&mid.id)), Err(AgentError::Orchestrator(_))));
    assert!(matches!(store.set_orchestrator(&lead.id, Some(&mid.id)), Err(AgentError::Orchestrator(_))), "lead <- mid, so mid cannot answer to... lead answering to mid is a ring of two");
    assert!(matches!(store.set_orchestrator(&lead.id, Some(&worker.id)), Err(AgentError::Orchestrator(_))), "a ring of three");
    assert_eq!(store.get(&lead.id).unwrap().unwrap().orchestrator_id, None, "a refused link changed nothing");

    // an orchestrator that others answer to is not removed, and the refusal names them
    let refused = store.remove(&lead.id).unwrap_err();
    assert!(matches!(&refused, AgentError::Orchestrator(why) if why.contains("mid")), "{refused:?}");
    assert!(store.get(&lead.id).unwrap().is_some());
    // taking them off it, then it goes; the chain below stays whole
    store.set_orchestrator(&mid.id, None).unwrap();
    store.remove(&lead.id).unwrap();
    assert_eq!(store.get(&worker.id).unwrap().unwrap().orchestrator_id.as_deref(), Some(mid.id.as_str()));
    // an agent that answers to someone may itself be removed
    store.remove(&worker.id).unwrap();
}

#[test]
fn two_writers_each_making_a_link_that_is_fine_alone_do_not_make_a_ring() {
    let dir = Dir::new();
    let path = file(&dir);
    let (a, b) = {
        let mut store = AgentStore::open(&path).unwrap();
        (made(&mut store, PROJECT, "a"), made(&mut store, PROJECT, "b"))
    };
    for round in 0..20 {
        // each round starts with nobody answering to anybody
        {
            let mut store = AgentStore::open(&path).unwrap();
            store.set_orchestrator(&a.id, None).unwrap();
            store.set_orchestrator(&b.id, None).unwrap();
        }
        let barrier = Arc::new(Barrier::new(2));
        let handles: Vec<_> = [(a.id.clone(), b.id.clone()), (b.id.clone(), a.id.clone())]
            .into_iter()
            .map(|(agent, boss)| {
                let (path, barrier) = (path.clone(), barrier.clone());
                std::thread::spawn(move || {
                    let mut store = AgentStore::open(&path).unwrap();
                    barrier.wait();
                    store.set_orchestrator(&agent, Some(&boss))
                })
            })
            .collect();
        let outcomes: Vec<_> = handles.into_iter().map(|h| h.join().unwrap()).collect();
        let linked = outcomes.iter().filter(|o| o.is_ok()).count();
        assert_eq!(linked, 1, "round {round}: exactly one of two opposite links is made, got {outcomes:?}");
        // the one that lost waited for the other and was then told why (the ring), not turned away with a busy file
        let refused = outcomes.iter().find_map(|o| o.as_ref().err()).unwrap();
        assert!(matches!(refused, AgentError::Orchestrator(why) if why.contains("ring")), "round {round}: the loser is refused for the ring, got {refused:?}");
        let store = AgentStore::open(&path).unwrap();
        let (a_now, b_now) = (store.get(&a.id).unwrap().unwrap(), store.get(&b.id).unwrap().unwrap());
        assert!(a_now.orchestrator_id.is_none() || b_now.orchestrator_id.is_none(), "round {round}: a ring was stored");
    }
}

#[test]
fn a_file_from_a_newer_layout_or_made_by_something_else_is_refused_and_left_as_it_was() {
    let dir = Dir::new();

    let newer = dir.path().join("newer.db");
    {
        let conn = Connection::open(&newer).unwrap();
        conn.execute_batch(&format!("CREATE TABLE agents (id TEXT); PRAGMA application_id = {APPLICATION_ID}; PRAGMA user_version = 99;")).unwrap();
    }
    let before = std::fs::read(&newer).unwrap();
    assert_eq!(AgentStore::open(&newer).err(), Some(AgentError::UnsupportedLayout { found: 99, supported: 1 }));
    assert_eq!(std::fs::read(&newer).unwrap(), before, "a newer file is left byte for byte");

    let foreign = dir.path().join("foreign.db");
    {
        let conn = Connection::open(&foreign).unwrap();
        conn.execute_batch("CREATE TABLE notes (text TEXT); INSERT INTO notes VALUES ('keep me');").unwrap();
    }
    let before = std::fs::read(&foreign).unwrap();
    assert!(matches!(AgentStore::open(&foreign), Err(AgentError::NotAnAgentsFile(_))));
    assert_eq!(std::fs::read(&foreign).unwrap(), before, "a file made by something else is left byte for byte");

    // and the other way: the session log is not made in the agents file (it would add its table to it)
    let agents = dir.path().join("agents-only.db");
    drop(AgentStore::open(&agents).unwrap());
    let before = std::fs::read(&agents).unwrap();
    assert!(matches!(dream_command_lib::supervisor::event_log::EventLog::open(&agents), Err(dream_command_lib::supervisor::event_log::LogError::NotALog(_))));
    assert_eq!(std::fs::read(&agents).unwrap(), before, "the agents file is left byte for byte by an attempt to open it as a log");

    // the session log is such a file: agents do not go into it
    let log = dir.path().join("sessions.db");
    {
        dream_command_lib::supervisor::event_log::EventLog::open(&log).unwrap();
    }
    let before = std::fs::read(&log).unwrap();
    assert!(matches!(AgentStore::open(&log), Err(AgentError::NotAnAgentsFile(_))), "the session log is layout 1 too and is not an agents file");
    assert_eq!(std::fs::read(&log).unwrap(), before, "and it is left byte for byte");

    // a file of another layout number and no mark of ours is not ours either
    let marked_elsewhere = dir.path().join("elsewhere.db");
    {
        let conn = Connection::open(&marked_elsewhere).unwrap();
        conn.execute_batch("PRAGMA user_version = 99;").unwrap();
    }
    assert!(matches!(AgentStore::open(&marked_elsewhere), Err(AgentError::NotAnAgentsFile(_))));
}

#[test]
fn the_file_itself_refuses_an_orchestrator_that_does_not_exist() {
    let dir = Dir::new();
    let path = file(&dir);
    let mut store = AgentStore::open(&path).unwrap();
    let agent = made(&mut store, PROJECT, "a");
    // another connection, as a second copy of the app or a stray tool would be: the file's own constraint holds without the store
    let other = Connection::open(&path).unwrap();
    other.execute_batch("PRAGMA foreign_keys = ON").unwrap();
    let attempt = other.execute("UPDATE agents SET orchestrator_id = 'ghost' WHERE id = ?1", [&agent.id]);
    assert!(attempt.is_err(), "a link to nothing is refused by the file");
}
