// Hand-offs between agents (ADR 0022): kept in `handoffs.db`, a file of Dream Command's own. Everything here runs against a
// real file, a second handle to it, and writers on threads; the agents are made in a real `agents.db`.

mod support;

use std::sync::{Arc, Barrier};

use dream_command_lib::agents::{Agent, AgentStore, NewAgent};
use dream_command_lib::handoffs::{HandoffError, HandoffStore, Status, APPLICATION_ID, MAX_OPEN_PER_PROJECT, MAX_OPEN_PER_TARGET, MAX_REPLY, MAX_TASK};
use rusqlite::Connection;
use support::Dir;

const PROJECT: &str = "C:/work/app";

fn agent(store: &mut AgentStore, project: &str, name: &str, boss: Option<&Agent>) -> Agent {
    let made = store.create(&NewAgent { project: project.to_string(), name: name.to_string(), backend: "claude".to_string(), model: None, role: String::new(), profile: None }).unwrap();
    match boss {
        Some(b) => store.set_orchestrator(&made.id, Some(&b.id)).unwrap(),
        None => made,
    }
}

/// A boss and two agents that answer to it, in one project, and an agent of the project that answers to nobody.
struct Team {
    boss: Agent,
    writer: Agent,
    tester: Agent,
    loner: Agent,
}

fn team(dir: &Dir) -> Team {
    let mut agents = AgentStore::open(&dir.path().join("agents.db")).unwrap();
    let boss = agent(&mut agents, PROJECT, "boss", None);
    let writer = agent(&mut agents, PROJECT, "writer", Some(&boss));
    let tester = agent(&mut agents, PROJECT, "tester", Some(&boss));
    let loner = agent(&mut agents, PROJECT, "loner", None);
    Team { boss, writer, tester, loner }
}

fn file(dir: &Dir) -> std::path::PathBuf {
    dir.path().join("handoffs.db")
}

#[test]
fn a_v1_handoffs_file_migrates_without_inventing_a_thread() {
    let dir = Dir::new();
    let team = team(&dir);
    let conn = Connection::open(file(&dir)).unwrap();
    conn.execute_batch(&format!("PRAGMA application_id = {APPLICATION_ID}; PRAGMA user_version = 1;
        CREATE TABLE handoffs (
            id TEXT PRIMARY KEY, project TEXT NOT NULL, sender_id TEXT NOT NULL, target_id TEXT NOT NULL,
            task TEXT NOT NULL, status TEXT NOT NULL, reply TEXT, failure TEXT,
            sender_seen INTEGER NOT NULL DEFAULT 0, created_ms INTEGER NOT NULL, updated_ms INTEGER NOT NULL
        );")).unwrap();
    conn.execute("INSERT INTO handoffs (id, project, sender_id, target_id, task, status, created_ms, updated_ms) VALUES (?1, ?2, ?3, ?4, 'old work', 'replied', 1, 2)",
        rusqlite::params!["legacy", PROJECT, team.boss.id, team.writer.id]).unwrap();
    drop(conn);

    let mut store = HandoffStore::open(&file(&dir)).unwrap();
    let old = store.get("legacy").unwrap().unwrap();
    assert_eq!((old.task.as_str(), old.status, old.thread_id), ("old work", Status::Replied, None));
    let linked = store.send_in_thread(&team.boss, &team.writer, "new work", Some("thread-1")).unwrap();
    assert_eq!(linked.thread_id.as_deref(), Some("thread-1"));
    drop(store);
    let reopened = HandoffStore::open(&file(&dir)).unwrap();
    assert_eq!(reopened.get("legacy").unwrap().unwrap().thread_id, None);
    assert_eq!(reopened.get(&linked.id).unwrap().unwrap().thread_id.as_deref(), Some("thread-1"));
    let conn = Connection::open(file(&dir)).unwrap();
    assert_eq!(conn.query_row("PRAGMA user_version", [], |row| row.get::<_, i64>(0)).unwrap(), 2);
}

#[test]
fn a_task_is_stored_read_by_its_two_ends_and_by_nobody_else_and_survives_a_reopen() {
    let dir = Dir::new();
    let t = team(&dir);
    let mut store = HandoffStore::open(&file(&dir)).unwrap();

    let sent = store.send(&t.boss, &t.writer, "write the parser\nand its tests\twith a tab").unwrap();
    assert_eq!(sent.status, Status::Sent);
    assert_eq!((sent.sender_id.as_str(), sent.target_id.as_str(), sent.project.as_str()), (t.boss.id.as_str(), t.writer.id.as_str(), PROJECT));
    assert_eq!(sent.task, "write the parser\nand its tests\twith a tab", "a task is kept as it was written");
    assert_eq!((sent.reply.clone(), sent.failure.clone()), (None, None));

    // the sender and the target read it; the other agent of the team and an agent that does not exist are told there is none,
    // in the words they are told for an id that does not exist
    assert_eq!(store.read_as(&sent.id, &t.boss.id).unwrap(), sent);
    assert_eq!(store.read_as(&sent.id, &t.writer.id).unwrap(), sent);
    let other = store.read_as(&sent.id, &t.tester.id).unwrap_err();
    let missing = store.read_as("h-nothing", &t.tester.id).unwrap_err();
    assert!(matches!(other, HandoffError::NotFound(_)), "{other:?}");
    assert_eq!(other.to_string().replace(&sent.id, "ID"), missing.to_string().replace("h-nothing", "ID"));
    assert!(matches!(store.read_as(&sent.id, "a-nobody"), Err(HandoffError::NotFound(_))));

    // the window and the supervisor read by id and by project, newest first
    let second = store.send(&t.boss, &t.tester, "run the suite").unwrap();
    assert_eq!(store.get(&sent.id).unwrap(), Some(sent.clone()));
    assert_eq!(store.list(PROJECT).unwrap(), vec![second.clone(), sent.clone()]);
    assert_eq!(store.list("C:/work/nothing").unwrap(), vec![]);

    drop(store);
    let again = HandoffStore::open(&file(&dir)).unwrap();
    assert_eq!(again.list(PROJECT).unwrap(), vec![second, sent], "what was written is there after the file is opened again");
}

#[test]
fn work_is_handed_only_down_the_tree_inside_one_project() {
    let dir = Dir::new();
    let t = team(&dir);
    let mut agents = AgentStore::open(&dir.path().join("agents.db")).unwrap();
    let elsewhere = agent(&mut agents, "C:/work/other", "elsewhere", None);
    let mut store = HandoffStore::open(&file(&dir)).unwrap();

    // up, sideways, to itself, to an agent that answers to nobody, and across projects: each refused with the reason
    for (from, to, why) in [
        (&t.writer, &t.boss, "does not answer to"),
        (&t.writer, &t.tester, "does not answer to"),
        (&t.boss, &t.boss, "itself"),
        (&t.boss, &t.loner, "does not answer to"),
        (&t.boss, &elsewhere, "another project"),
    ] {
        let refused = store.send(from, to, "do it").unwrap_err();
        assert!(matches!(refused, HandoffError::NotAllowed(_)), "{} -> {}: {refused:?}", from.name, to.name);
        assert!(refused.to_string().contains(why), "{} -> {}: {refused}", from.name, to.name);
    }
    assert_eq!(store.list(PROJECT).unwrap(), vec![], "a refused hand-off writes nothing");

    // the rule is read from the records the caller passes, so a record that says an agent answers to the sender is what decides:
    // a target that has been moved under another orchestrator is refused with the record read afterwards
    let moved = agents.set_orchestrator(&t.writer.id, Some(&t.tester.id)).unwrap();
    assert!(matches!(store.send(&t.boss, &moved, "do it"), Err(HandoffError::NotAllowed(_))));
    assert!(store.send(&t.tester, &moved, "do it").is_ok());
}

#[test]
fn the_status_moves_one_way_and_a_reply_is_given_once_and_only_by_the_target() {
    let dir = Dir::new();
    let t = team(&dir);
    let mut store = HandoffStore::open(&file(&dir)).unwrap();
    let h = store.send(&t.boss, &t.writer, "write the parser").unwrap();

    // it cannot be delivered twice
    let delivered = store.mark_delivered(&h.id).unwrap();
    assert_eq!(delivered.status, Status::Delivered);
    assert!(delivered.updated_ms >= h.updated_ms);
    assert!(matches!(store.mark_delivered(&h.id), Err(HandoffError::WrongState(_))));

    // only the target answers: the sender, another agent and a stranger are told there is no such hand-off, and nothing changes
    for who in [&t.boss.id, &t.tester.id, &"a-nobody".to_string()] {
        assert!(matches!(store.reply(&h.id, who, "done"), Err(HandoffError::NotFound(_))), "{who}");
    }
    assert_eq!(store.get(&h.id).unwrap().unwrap().status, Status::Delivered);

    let replied = store.reply(&h.id, &t.writer.id, "parser written, 14 tests").unwrap();
    assert_eq!((replied.status, replied.reply.as_deref()), (Status::Replied, Some("parser written, 14 tests")));
    assert_eq!(replied.task, "write the parser", "an answer does not change the task");
    // once: a second answer, a failure and a late delivery all leave it as it was
    assert!(matches!(store.reply(&h.id, &t.writer.id, "again"), Err(HandoffError::WrongState(_))));
    assert!(matches!(store.fail(&h.id, "too late"), Err(HandoffError::WrongState(_))));
    assert!(matches!(store.mark_delivered(&h.id), Err(HandoffError::WrongState(_))));
    assert_eq!(store.get(&h.id).unwrap().unwrap().reply.as_deref(), Some("parser written, 14 tests"));

    // a target that answers before the supervisor has written down that it was nudged answers a hand-off that is still `sent`; the
    // late note that it was delivered is then refused and changes nothing
    let early = store.send(&t.boss, &t.tester, "run the suite").unwrap();
    assert_eq!(early.status, Status::Sent);
    assert_eq!(store.reply(&early.id, &t.tester.id, "all green").unwrap().status, Status::Replied);
    assert!(matches!(store.mark_delivered(&early.id), Err(HandoffError::WrongState(_))));
    assert_eq!(store.get(&early.id).unwrap().unwrap().status, Status::Replied);

    // a failure keeps its reason, ends the hand-off, and can be made from sent or delivered; an answer to a failed one is refused
    let a = store.send(&t.boss, &t.writer, "one").unwrap();
    let failed = store.fail(&a.id, "the session could not be started").unwrap();
    assert_eq!((failed.status, failed.failure.as_deref()), (Status::Failed, Some("the session could not be started")));
    let b = store.send(&t.boss, &t.writer, "two").unwrap();
    store.mark_delivered(&b.id).unwrap();
    assert_eq!(store.fail(&b.id, "the target ended its turn without replying").unwrap().status, Status::Failed);
    assert!(matches!(store.reply(&b.id, &t.writer.id, "late"), Err(HandoffError::WrongState(_))));
    assert!(matches!(store.mark_delivered(&a.id), Err(HandoffError::WrongState(_))));
    for bad in ["", "   ", &"x".repeat(1001), "bell\u{7}"] {
        let c = store.send(&t.boss, &t.tester, "three").unwrap();
        assert!(matches!(store.fail(&c.id, bad), Err(HandoffError::Invalid(_))), "{bad:?}");
        assert_eq!(store.get(&c.id).unwrap().unwrap().status, Status::Sent, "a refused reason changes nothing");
        store.fail(&c.id, "done with it").unwrap();
    }
    assert!(matches!(store.mark_delivered("h-nothing"), Err(HandoffError::NotFound(_))));
}

#[test]
fn a_task_and_a_reply_have_limits_and_are_refused_whole_never_cut() {
    let dir = Dir::new();
    let t = team(&dir);
    let mut store = HandoffStore::open(&file(&dir)).unwrap();

    // the longest task is kept to the byte, multi-byte characters included; one byte more is refused
    let longest = "é".repeat(MAX_TASK / 2);
    assert_eq!(longest.len(), MAX_TASK);
    let kept = store.send(&t.boss, &t.writer, &longest).unwrap();
    assert_eq!(store.get(&kept.id).unwrap().unwrap().task, longest);
    for refused in [format!("{longest}x"), String::new(), "  \n\t ".to_string(), "bell\u{7}".to_string(), "nul\u{0}byte".to_string(), "esc\u{1b}[0m".to_string()] {
        assert!(matches!(store.send(&t.boss, &t.writer, &refused), Err(HandoffError::Invalid(_))), "{:?}", refused.chars().take(12).collect::<String>());
    }
    assert!(store.send(&t.boss, &t.writer, "line\r\nbreaks and\ttabs are text").is_ok());
    assert_eq!(store.list(PROJECT).unwrap().len(), 2, "a refused task is not written");

    // and the same for a reply
    store.mark_delivered(&kept.id).unwrap();
    for refused in ["x".repeat(MAX_REPLY + 1), String::new(), "bell\u{7}".to_string()] {
        assert!(matches!(store.reply(&kept.id, &t.writer.id, &refused), Err(HandoffError::Invalid(_))), "{:?}", refused.chars().take(12).collect::<String>());
    }
    assert_eq!(store.get(&kept.id).unwrap().unwrap().status, Status::Delivered, "a refused reply leaves the hand-off waiting for one");
    let reply = "é".repeat(MAX_REPLY / 2);
    assert_eq!(reply.len(), MAX_REPLY);
    assert_eq!(store.reply(&kept.id, &t.writer.id, &reply).unwrap().reply.as_deref(), Some(reply.as_str()));
}

#[test]
fn open_hand_offs_are_capped_for_a_target_and_for_a_project_and_an_answer_makes_room() {
    let dir = Dir::new();
    let t = team(&dir);
    let mut agents = AgentStore::open(&dir.path().join("agents.db")).unwrap();
    let mut store = HandoffStore::open(&file(&dir)).unwrap();

    let mut sent = Vec::new();
    for i in 0..MAX_OPEN_PER_TARGET {
        sent.push(store.send(&t.boss, &t.writer, &format!("task {i}")).unwrap());
    }
    let over = store.send(&t.boss, &t.writer, "one too many").unwrap_err();
    assert!(matches!(over, HandoffError::TooMany(_)) && over.to_string().contains("writer"), "{over}");
    // another target of the same boss has its own room
    assert!(store.send(&t.boss, &t.tester, "not capped").is_ok());

    // a delivered hand-off is still open; an answered one makes room, and so does a failed one
    store.mark_delivered(&sent[0].id).unwrap();
    assert!(matches!(store.send(&t.boss, &t.writer, "still full"), Err(HandoffError::TooMany(_))));
    store.reply(&sent[0].id, &t.writer.id, "done").unwrap();
    assert!(store.send(&t.boss, &t.writer, "room for one").is_ok());
    assert!(matches!(store.send(&t.boss, &t.writer, "full again"), Err(HandoffError::TooMany(_))));
    store.fail(&sent[1].id, "gone").unwrap();
    assert!(store.send(&t.boss, &t.writer, "and one more").is_ok());

    // the project's room: agents of one project, each under its own cap, reach the project's cap together
    let mut crew = Vec::new();
    for i in 0..4 {
        crew.push(agent(&mut agents, PROJECT, &format!("crew-{i}"), Some(&t.boss)));
    }
    let open_now = store.list(PROJECT).unwrap().iter().filter(|h| h.status.is_open()).count() as i64;
    let mut room = MAX_OPEN_PER_PROJECT - open_now;
    'fill: for member in &crew {
        for i in 0..MAX_OPEN_PER_TARGET {
            if room == 0 {
                break 'fill;
            }
            store.send(&t.boss, member, &format!("crew task {i}")).unwrap();
            room -= 1;
        }
    }
    assert_eq!(room, 0, "the crew was enough to fill the project");
    let full = store.send(&t.boss, &crew[3], "the project is full").unwrap_err();
    assert!(matches!(full, HandoffError::TooMany(_)) && full.to_string().contains("project"), "{full}");
    // another project is not held by this one's cap
    let other_boss = agent(&mut agents, "C:/work/other", "boss", None);
    let other = agent(&mut agents, "C:/work/other", "worker", Some(&other_boss));
    assert!(store.send(&other_boss, &other, "has its own room").is_ok());
}

#[test]
fn two_writers_cannot_each_take_the_last_place() {
    let dir = Dir::new();
    let t = team(&dir);
    drop(HandoffStore::open(&file(&dir)).unwrap());
    let barrier = Arc::new(Barrier::new(16));
    let mut threads = Vec::new();
    for i in 0..16 {
        let (path, barrier, boss, writer) = (file(&dir), barrier.clone(), t.boss.clone(), t.writer.clone());
        threads.push(std::thread::spawn(move || {
            let mut store = HandoffStore::open(&path).unwrap();
            barrier.wait();
            store.send(&boss, &writer, &format!("task {i}"))
        }));
    }
    let results: Vec<_> = threads.into_iter().map(|h| h.join().unwrap()).collect();
    let ok = results.iter().filter(|r| r.is_ok()).count() as i64;
    assert_eq!(ok, MAX_OPEN_PER_TARGET, "sixteen writers at once, and exactly the cap got in: {results:?}");
    for refused in results.iter().filter_map(|r| r.as_ref().err()) {
        assert!(matches!(refused, HandoffError::TooMany(_)), "a writer that did not get in is told the target is full, not that the file was busy: {refused:?}");
    }
    assert_eq!(HandoffStore::open(&file(&dir)).unwrap().open_for(&t.writer.id).unwrap().len() as i64, MAX_OPEN_PER_TARGET);
}

#[test]
fn a_sender_sees_what_is_open_and_what_ended_until_it_has_read_it() {
    let dir = Dir::new();
    let t = team(&dir);
    let mut store = HandoffStore::open(&file(&dir)).unwrap();
    let a = store.send(&t.boss, &t.writer, "a").unwrap();
    let b = store.send(&t.boss, &t.tester, "b").unwrap();
    let c = store.send(&t.boss, &t.writer, "c").unwrap();
    store.mark_delivered(&a.id).unwrap();
    store.reply(&a.id, &t.writer.id, "a done").unwrap();
    store.fail(&c.id, "gone").unwrap();

    let ids = |list: Vec<dream_command_lib::handoffs::Handoff>| list.into_iter().map(|h| (h.id, h.status)).collect::<Vec<_>>();
    assert_eq!(ids(store.check_replies(&t.boss.id).unwrap()), vec![(a.id.clone(), Status::Replied), (b.id.clone(), Status::Sent), (c.id.clone(), Status::Failed)]);
    // it is the sender's list: the target's and a stranger's are empty, and the target reading its own task takes nothing off it
    assert_eq!(store.check_replies(&t.writer.id).unwrap(), vec![]);
    assert_eq!(store.check_replies("a-nobody").unwrap(), vec![]);
    store.read_as(&a.id, &t.writer.id).unwrap();
    assert_eq!(store.check_replies(&t.boss.id).unwrap().len(), 3);

    // reading an ended one takes it off; reading one still open does not; and it is not read again by being listed
    store.read_as(&a.id, &t.boss.id).unwrap();
    store.read_as(&b.id, &t.boss.id).unwrap();
    assert_eq!(ids(store.check_replies(&t.boss.id).unwrap()), vec![(b.id.clone(), Status::Sent), (c.id.clone(), Status::Failed)]);
    store.read_as(&c.id, &t.boss.id).unwrap();
    assert_eq!(ids(store.check_replies(&t.boss.id).unwrap()), vec![(b.id.clone(), Status::Sent)]);
    // when the open one ends it comes back, once, and the open ones of a target are what it still owes
    assert_eq!(store.open_for(&t.tester.id).unwrap().len(), 1);
    store.mark_delivered(&b.id).unwrap();
    store.reply(&b.id, &t.tester.id, "b done").unwrap();
    assert_eq!(store.open_for(&t.tester.id).unwrap(), vec![]);
    assert_eq!(ids(store.check_replies(&t.boss.id).unwrap()), vec![(b.id.clone(), Status::Replied)]);
}

#[test]
fn the_file_is_marked_synced_and_a_file_that_is_not_ours_is_refused_and_left_as_it_was() {
    let dir = Dir::new();
    let path = file(&dir);
    let store = HandoffStore::open(&path).unwrap();
    assert_eq!(store.settings().unwrap(), ("wal".to_string(), 2), "write-ahead logging, every commit synced to disk");
    drop(store);
    let conn = Connection::open(&path).unwrap();
    let (mark, layout): (i64, i64) = conn.query_row("SELECT a.application_id, u.user_version FROM pragma_application_id a, pragma_user_version u", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    assert_eq!((mark, layout), (0x4443_4848, 2));
    drop(conn);

    // a newer layout of ours, and the very next number
    for (name, layout) in [("newer.db", 99), ("next.db", 3)] {
        let p = dir.path().join(name);
        {
            let conn = Connection::open(&p).unwrap();
            conn.execute_batch(&format!("CREATE TABLE handoffs (id TEXT); PRAGMA application_id = {APPLICATION_ID}; PRAGMA user_version = {layout};")).unwrap();
        }
        let before = std::fs::read(&p).unwrap();
        assert_eq!(HandoffStore::open(&p).err(), Some(HandoffError::UnsupportedLayout { found: layout, supported: 2 }));
        assert_eq!(std::fs::read(&p).unwrap(), before, "{name} is left byte for byte");
    }

    // a file made by something else, and a file of layout 1 with another mark
    let foreign = dir.path().join("foreign.db");
    {
        let conn = Connection::open(&foreign).unwrap();
        conn.execute_batch("CREATE TABLE notes (text TEXT); INSERT INTO notes VALUES ('keep me');").unwrap();
    }
    let before = std::fs::read(&foreign).unwrap();
    assert!(matches!(HandoffStore::open(&foreign), Err(HandoffError::NotAHandoffsFile(_))));
    assert_eq!(std::fs::read(&foreign).unwrap(), before);

    // the other two files of Dream Command are layout 1 as well: neither is taken for this one, and neither takes this one
    let log = dir.path().join("sessions.db");
    dream_command_lib::supervisor::event_log::EventLog::open(&log).unwrap();
    let agents = dir.path().join("agents.db");
    drop(AgentStore::open(&agents).unwrap());
    for other in [&log, &agents] {
        let before = std::fs::read(other).unwrap();
        assert!(matches!(HandoffStore::open(other), Err(HandoffError::NotAHandoffsFile(_))), "{other:?}");
        assert_eq!(std::fs::read(other).unwrap(), before, "{other:?} is left byte for byte by an attempt to open it as the hand-offs file");
    }
    let before = std::fs::read(&path).unwrap();
    assert!(matches!(dream_command_lib::supervisor::event_log::EventLog::open(&path), Err(dream_command_lib::supervisor::event_log::LogError::NotALog(_))));
    assert!(AgentStore::open(&path).is_err(), "the agents store refuses the hand-offs file");
    assert_eq!(std::fs::read(&path).unwrap(), before, "the hand-offs file is left byte for byte by the other two");
}

#[test]
fn handles_sending_at_the_same_instant_never_make_the_same_id() {
    // eight handles, each with a boss and a target of its own project (so no project's room is the limit), eight rounds with every
    // writer let go at once: 64 hand-offs, none refused, and no two with one id (a count kept by each handle did make the same id
    // for two handles in the same tick of the clock)
    let dir = Dir::new();
    let mut agents = AgentStore::open(&dir.path().join("agents.db")).unwrap();
    let pairs: Vec<(Agent, Agent)> = (0..8)
        .map(|i| {
            let project = format!("C:/work/app-{i}");
            let boss = agent(&mut agents, &project, "boss", None);
            let worker = agent(&mut agents, &project, "worker", Some(&boss));
            (boss, worker)
        })
        .collect();
    drop(HandoffStore::open(&file(&dir)).unwrap());
    let barrier = Arc::new(Barrier::new(8));
    let mut threads = Vec::new();
    for (boss, target) in pairs {
        let (path, barrier) = (file(&dir), barrier.clone());
        threads.push(std::thread::spawn(move || {
            let mut store = HandoffStore::open(&path).unwrap();
            (0..8).map(|round| {
                barrier.wait();
                store.send(&boss, &target, &format!("round {round}")).map(|h| h.id)
            }).collect::<Vec<_>>()
        }));
    }
    let ids: Vec<String> = threads.into_iter().flat_map(|t| t.join().unwrap()).map(|r| r.expect("no writer is refused: each target has room for eight and each project for thirty-two")).collect();
    assert_eq!(ids.len(), 64);
    let mut sorted = ids.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(sorted.len(), 64, "every hand-off has an id of its own");
}

#[test]
fn what_is_open_is_listed_across_projects_oldest_first_and_only_what_is_open() {
    let dir = Dir::new();
    let mut agents = AgentStore::open(&dir.path().join("agents.db")).unwrap();
    let boss = agent(&mut agents, PROJECT, "boss", None);
    let writer = agent(&mut agents, PROJECT, "writer", Some(&boss));
    let other_boss = agent(&mut agents, "C:/work/other", "boss", None);
    let other_writer = agent(&mut agents, "C:/work/other", "writer", Some(&other_boss));
    let mut store = HandoffStore::open(&file(&dir)).unwrap();
    let sent = store.send(&boss, &writer, "one").unwrap();
    let delivered = store.send(&other_boss, &other_writer, "two").unwrap();
    store.mark_delivered(&delivered.id).unwrap();
    let replied = store.send(&boss, &writer, "three").unwrap();
    store.reply(&replied.id, &writer.id, "done").unwrap();
    let failed = store.send(&boss, &writer, "four").unwrap();
    store.fail(&failed.id, "no").unwrap();
    let open = store.open_all().unwrap();
    assert_eq!(open.iter().map(|h| h.id.clone()).collect::<Vec<_>>(), vec![sent.id, delivered.id], "the open ones of both projects, oldest first");
}
