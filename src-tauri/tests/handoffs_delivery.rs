// Delivery of hand-offs (ADR 0022): what happens after a task or a reply is committed. A scripted stand-in for the supervisor
// says which sessions exist and in what state, takes the messages, and is told when turns end; the stores are real files and the
// tools are the real tools, so a task goes in through `send_task` and an answer through `reply`.

mod support;

use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use dream_command_lib::agents::{Agent, AgentStore, NewAgent};
use dream_command_lib::handoffs::delivery::{Delivery, DeliveryHost, FROM};
use dream_command_lib::handoffs::mcp::{self, Answer};
use dream_command_lib::handoffs::tools::{HandoffTools, Roster};
use dream_command_lib::handoffs::{HandoffStore, Status};
use dream_command_lib::supervisor::protocol::{Event, EventKind, SessionState};
use serde_json::{json, Value};
use support::{wait_until, Dir};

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
struct Fake {
    /// (session, agent, state)
    sessions: Vec<(String, String, SessionState)>,
    sent: Vec<(String, String)>,
    started: Vec<String>,
    resumed: Vec<String>,
    start_error: Option<String>,
    resume_error: Option<String>,
    send_failures: u32,
    /// Every try to say something, the ones the session refused too.
    attempts: u32,
    next: u32,
    /// The next time the host is asked for this agent's session, a turn has just ended: the event goes in, and the session reads idle.
    arm: Option<(Sender<Event>, String)>,
}

#[derive(Default)]
struct FakeHost(Mutex<Fake>);

impl FakeHost {
    fn give(&self, agent: &str, state: SessionState) -> String {
        let mut f = self.0.lock().unwrap();
        f.next += 1;
        let id = format!("s{}", f.next);
        f.sessions.push((id.clone(), agent.to_string(), state));
        id
    }
    fn set(&self, session: &str, state: SessionState) {
        for s in self.0.lock().unwrap().sessions.iter_mut().filter(|s| s.0 == session) {
            s.2 = state;
        }
    }
    fn sent(&self) -> Vec<(String, String)> {
        self.0.lock().unwrap().sent.clone()
    }
    fn session_of_for_test(&self, agent: &str) -> String {
        self.session_of(agent).expect("the agent has a session").0
    }
}

impl DeliveryHost for FakeHost {
    fn session_of(&self, agent: &str) -> Option<(String, SessionState)> {
        let mut f = self.0.lock().unwrap();
        if f.arm.as_ref().is_some_and(|(_, a)| a == agent) {
            let (tx, _) = f.arm.take().unwrap();
            let session = f.sessions.iter().find(|s| s.1 == agent && s.2 != SessionState::Ended).map(|s| s.0.clone()).unwrap();
            for s in f.sessions.iter_mut().filter(|s| s.0 == session) {
                s.2 = SessionState::Idle;
            }
            tx.send(Event { v: 1, session_id: session, seq: 9_999, at_ms: 0, kind: EventKind::TurnEnded { ok: true, reason: None } }).unwrap();
        }
        drop(f);
        self.0.lock().unwrap().sessions.iter().find(|s| s.1 == agent && s.2 != SessionState::Ended).map(|s| (s.0.clone(), s.2))
    }
    fn agent_of(&self, session: &str) -> Option<String> {
        self.0.lock().unwrap().sessions.iter().find(|s| s.0 == session).map(|s| s.1.clone())
    }
    fn start(&self, agent: &str) -> Result<String, String> {
        let mut f = self.0.lock().unwrap();
        if let Some(why) = f.start_error.clone() {
            return Err(why);
        }
        f.next += 1;
        let id = format!("s{}", f.next);
        f.sessions.push((id.clone(), agent.to_string(), SessionState::Idle));
        f.started.push(agent.to_string());
        Ok(id)
    }
    fn resume(&self, session: &str) -> Result<(), String> {
        let mut f = self.0.lock().unwrap();
        f.resumed.push(session.to_string());
        if let Some(why) = f.resume_error.clone() {
            return Err(why);
        }
        for s in f.sessions.iter_mut().filter(|s| s.0 == session) {
            s.2 = SessionState::Idle;
        }
        Ok(())
    }
    fn send(&self, session: &str, text: &str) -> Result<(), String> {
        let mut f = self.0.lock().unwrap();
        f.attempts += 1;
        if f.send_failures > 0 {
            f.send_failures -= 1;
            return Err("the session is not idle".to_string());
        }
        f.sent.push((session.to_string(), text.to_string()));
        // a session that takes a message is running until its turn ends
        for s in f.sessions.iter_mut().filter(|s| s.0 == session) {
            s.2 = SessionState::Running;
        }
        Ok(())
    }
}

struct Rig {
    dir: Dir,
    host: Arc<FakeHost>,
    delivery: Arc<Delivery>,
    tools: HandoffTools,
    events: Sender<Event>,
    boss: Agent,
    writer: Agent,
    tester: Agent,
    seq: Mutex<u64>,
}

fn rig() -> Rig {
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
    let tester = make("tester", Some(&boss));
    let roster: Arc<dyn Roster> = Arc::new(AgentsRoster(Mutex::new(agents)));
    let store = Arc::new(Mutex::new(HandoffStore::open(&dir.path().join("handoffs.db")).unwrap()));
    let delivery = Delivery::new(store.clone(), roster.clone());
    let tools = HandoffTools::new(store, roster, delivery.clone());
    let host = Arc::new(FakeHost::default());
    let (events, rx) = channel();
    let weak: std::sync::Weak<dyn DeliveryHost> = Arc::downgrade(&(host.clone() as Arc<dyn DeliveryHost>));
    delivery.attach(weak, rx);
    Rig { dir, host, delivery, tools, events, boss, writer, tester, seq: Mutex::new(0) }
}

impl Rig {
    fn call(&self, caller: &Agent, tool: &str, args: Value) -> (String, bool) {
        let body = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": tool, "arguments": args}}).to_string();
        let Answer::Json(text) = mcp::handle(&self.tools, &caller.id, &body) else { panic!("answered") };
        let v: Value = serde_json::from_str(&text).unwrap();
        (v["result"]["content"][0]["text"].as_str().unwrap().to_string(), v["result"]["isError"].as_bool().unwrap())
    }

    /// `send_task`, and the id of the hand-off it made.
    fn send(&self, from: &Agent, to: &str, text: &str) -> String {
        let (said, is_error) = self.call(from, "send_task", json!({"agent": to, "text": text}));
        assert!(!is_error, "{said}");
        said.split_whitespace().nth(1).unwrap().to_string()
    }

    fn send_from_store(&self, from: &Agent, to: &str, text: &str) -> String {
        self.send(from, to, text)
    }

    fn status(&self, id: &str) -> Status {
        HandoffStore::open(&self.dir.path().join("handoffs.db")).unwrap().get(id).unwrap().unwrap().status
    }

    fn handoff(&self, id: &str) -> dream_command_lib::handoffs::Handoff {
        HandoffStore::open(&self.dir.path().join("handoffs.db")).unwrap().get(id).unwrap().unwrap()
    }

    fn event(&self, session: &str, kind: EventKind) {
        let mut seq = self.seq.lock().unwrap();
        *seq += 1;
        self.events.send(Event { v: 1, session_id: session.to_string(), seq: *seq, at_ms: 0, kind }).unwrap();
    }

    fn turn_ends(&self, session: &str) {
        self.host.set(session, SessionState::Idle);
        self.event(session, EventKind::TurnEnded { ok: true, reason: None });
    }

    fn wait_status(&self, id: &str, want: Status) {
        wait_until(&format!("hand-off {id} to be {want:?}"), Duration::from_secs(10), || self.status(id) == want);
    }
}

fn quiet() {
    // long enough for several passes of the thread (it runs about every 100 ms)
    std::thread::sleep(Duration::from_millis(600));
}

#[test]
fn an_idle_target_is_nudged_with_a_sentence_that_names_the_hand_off_and_never_holds_the_task() {
    let r = rig();
    let s = r.host.give(&r.writer.id, SessionState::Idle);
    let id = r.send(&r.boss, "writer", "SECRET-TASK-TEXT: rewrite the parser");
    r.wait_status(&id, Status::Delivered);
    let sent = r.host.sent();
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0].0, s);
    assert!(sent[0].1.contains(&id) && sent[0].1.contains("\"boss\"") && sent[0].1.contains("read_handoff") && sent[0].1.contains("reply"), "{}", sent[0].1);
    assert!(!sent[0].1.contains("SECRET-TASK-TEXT") && !sent[0].1.contains("parser"), "the task is not put in the target's input: {}", sent[0].1);
    assert_eq!(FROM, "dream-command");
    assert!(r.host.0.lock().unwrap().started.is_empty(), "a session that was there is not started again");
}

#[test]
fn a_target_with_no_session_is_started_and_a_suspended_one_is_resumed_before_the_nudge() {
    let r = rig();
    let id = r.send(&r.boss, "writer", "write it");
    r.wait_status(&id, Status::Delivered);
    assert_eq!(r.host.0.lock().unwrap().started, vec![r.writer.id.clone()], "started once, as the agent");
    assert_eq!(r.host.sent().len(), 1);

    let s = r.host.give(&r.tester.id, SessionState::Suspended);
    let id2 = r.send(&r.boss, "tester", "test it");
    r.wait_status(&id2, Status::Delivered);
    assert_eq!(r.host.0.lock().unwrap().resumed, vec![s.clone()]);
    assert!(r.host.sent().iter().any(|(session, text)| *session == s && text.contains(&id2)));
    assert!(!r.host.0.lock().unwrap().started.contains(&r.tester.id), "a suspended session is resumed, not replaced");
}

#[test]
fn a_target_that_cannot_be_started_fails_the_hand_off_with_the_reason_and_the_sender_is_told() {
    let r = rig();
    r.host.0.lock().unwrap().start_error = Some("provider_unavailable: codex cannot be started yet".to_string());
    let boss_session = r.host.give(&r.boss.id, SessionState::Idle);
    let id = r.send(&r.boss, "writer", "write it");
    r.wait_status(&id, Status::Failed);
    let h = r.handoff(&id);
    assert!(h.failure.as_deref().unwrap().contains("could not be started") && h.failure.as_deref().unwrap().contains("codex cannot be started yet"), "{h:?}");
    wait_until("the sender to be told", Duration::from_secs(10), || !r.host.sent().is_empty());
    let (to, text) = r.host.sent().remove(0);
    assert_eq!(to, boss_session);
    assert!(text.contains(&id) && text.contains("failed") && text.contains("read_handoff") && text.contains("\"writer\""), "{text}");
    assert!(!text.contains("codex cannot be started yet"), "the reason is read with the tool, labelled, and is not in the nudge: {text}");
    assert!(r.host.0.lock().unwrap().started.is_empty());
}

#[test]
fn a_running_target_waits_for_its_turn_to_end_and_the_tasks_that_waited_go_in_one_message() {
    let r = rig();
    let s = r.host.give(&r.writer.id, SessionState::Running);
    let a = r.send(&r.boss, "writer", "first");
    let b = r.send(&r.boss, "writer", "second");
    quiet();
    assert!(r.host.sent().is_empty(), "nothing is said to a session that is mid-turn");
    assert_eq!((r.status(&a), r.status(&b)), (Status::Sent, Status::Sent));
    r.host.set(&s, SessionState::WaitingApproval);
    quiet();
    assert!(r.host.sent().is_empty(), "nor to one that waits for the owner's answer");

    r.host.set(&s, SessionState::Idle);
    r.wait_status(&a, Status::Delivered);
    r.wait_status(&b, Status::Delivered);
    let sent = r.host.sent();
    assert_eq!(sent.len(), 1, "one message for both: {sent:?}");
    assert!(sent[0].1.contains(&a) && sent[0].1.contains(&b));
    assert!(sent[0].1.find(&a).unwrap() < sent[0].1.find(&b).unwrap(), "the oldest first");
}

#[test]
fn a_task_answered_while_it_waited_is_not_put_to_the_agent_afterwards() {
    let r = rig();
    let w = r.host.give(&r.writer.id, SessionState::Running);
    let a = r.send(&r.boss, "writer", "first");
    quiet();
    assert_eq!(r.status(&a), Status::Sent);
    // the writer answers a hand-off that is still `sent` (it was read with the tool before the nudge was said), and then its turn ends
    let (said, is_error) = r.call(&r.writer, "reply", json!({"id": a, "text": "already done"}));
    assert!(!is_error, "{said}");
    r.host.set(&w, SessionState::Idle);
    quiet();
    assert!(r.host.sent().is_empty(), "nothing is said to the writer about a hand-off that was answered: {:?}", r.host.sent());
    assert_eq!(r.status(&a), Status::Replied);
}

#[test]
fn an_answer_nudges_the_sender_and_a_sender_with_no_session_is_not_started_for_it() {
    let r = rig();
    r.host.give(&r.writer.id, SessionState::Idle);
    let boss_session = r.host.give(&r.boss.id, SessionState::Idle);
    let id = r.send(&r.boss, "writer", "write it");
    r.wait_status(&id, Status::Delivered);
    r.turn_ends(&boss_session); // the boss's own turn (the one that sent the task) ends; the writer is still working
    let (said, is_error) = r.call(&r.writer, "reply", json!({"id": id, "text": "done, 14 tests"}));
    assert!(!is_error, "{said}");
    wait_until("the boss to be nudged", Duration::from_secs(10), || r.host.sent().iter().any(|(s, _)| *s == boss_session));
    let (_, text) = r.host.sent().into_iter().find(|(s, _)| *s == boss_session).unwrap();
    assert!(text.contains(&id) && text.contains("answered") && text.contains("\"writer\"") && !text.contains("14 tests"), "the answer is read with a tool, not pasted: {text}");

    // the boss's session ends: an answer to another task is in the store, and no session is started to say so
    r.host.set(&boss_session, SessionState::Ended);
    let writer_session = r.host.session_of_for_test(&r.writer.id);
    r.host.set(&writer_session, SessionState::Idle);
    let id2 = r.send_from_store(&r.boss, "writer", "again");
    r.wait_status(&id2, Status::Delivered);
    r.call(&r.writer, "reply", json!({"id": id2, "text": "done again"}));
    quiet();
    assert_eq!(r.status(&id2), Status::Replied);
    assert!(!r.host.0.lock().unwrap().started.contains(&r.boss.id), "no session is started for a reply");
}

#[test]
fn a_turn_that_ends_with_the_hand_off_unanswered_fails_it_and_one_that_was_answered_is_left_alone() {
    let r = rig();
    let boss_session = r.host.give(&r.boss.id, SessionState::Idle);
    let w = r.host.give(&r.writer.id, SessionState::Idle);
    let t = r.host.give(&r.tester.id, SessionState::Idle);
    let a = r.send(&r.boss, "writer", "write it");
    let b = r.send(&r.boss, "tester", "test it");
    r.wait_status(&a, Status::Delivered);
    r.wait_status(&b, Status::Delivered);
    // the tester answers; then both turns end
    let (_, is_error) = r.call(&r.tester, "reply", json!({"id": b, "text": "green"}));
    assert!(!is_error);
    wait_until("the boss to be told of the answer", Duration::from_secs(10), || r.host.sent().iter().any(|(s, text)| *s == boss_session && text.contains(&b)));
    r.turn_ends(&boss_session); // the boss's turn that read the answer ends, so it can be told the next thing
    r.turn_ends(&w);
    r.turn_ends(&t);
    r.wait_status(&a, Status::Failed);
    assert_eq!(r.status(&b), Status::Replied, "an answered hand-off is not failed by the end of the turn");
    assert!(r.handoff(&a).failure.unwrap().contains("ended its turn without answering"));
    wait_until("the boss to be told of the failure", Duration::from_secs(10), || r.host.sent().iter().any(|(s, text)| *s == boss_session && text.contains(&a) && text.contains("failed")));

    // a failed turn says so, and the reason is the session's
    let c = r.send(&r.boss, "writer", "again");
    r.wait_status(&c, Status::Delivered);
    r.host.set(&w, SessionState::Idle);
    r.event(&w, EventKind::TurnEnded { ok: false, reason: Some("the model refused".to_string()) });
    r.wait_status(&c, Status::Failed);
    assert!(r.handoff(&c).failure.unwrap().contains("the model refused"));
}

#[test]
fn a_session_that_breaks_or_ends_fails_what_was_delivered_to_it_and_not_what_is_still_waiting() {
    let r = rig();
    let w = r.host.give(&r.writer.id, SessionState::Idle);
    let a = r.send(&r.boss, "writer", "one");
    r.wait_status(&a, Status::Delivered);
    r.event(&w, EventKind::BackendFailed { reason: "the process died".to_string() });
    r.wait_status(&a, Status::Failed);
    assert!(r.handoff(&a).failure.unwrap().contains("the process died"));

    // one that is still `sent` (its target is mid-turn) survives the session ending: it is delivered when the agent has a session again
    r.host.set(&w, SessionState::Running);
    let b = r.send(&r.boss, "writer", "two");
    quiet();
    assert_eq!(r.status(&b), Status::Sent);
    r.host.set(&w, SessionState::Ended);
    r.event(&w, EventKind::SessionEnded { reason: "ended by the owner".to_string() });
    r.wait_status(&b, Status::Delivered);
    assert_eq!(r.host.0.lock().unwrap().started, vec![r.writer.id.clone()], "the agent got a new session, which took the message");

    // a session of an agent that is no one's, or events of a session nobody knows, change nothing
    r.event("s-unknown", EventKind::TurnEnded { ok: true, reason: None });
    quiet();
    assert_eq!(r.status(&b), Status::Delivered);

    // and the new session ending before it answers fails what was delivered to it
    let w2 = r.host.session_of_for_test(&r.writer.id);
    r.host.set(&w2, SessionState::Ended);
    r.event(&w2, EventKind::SessionEnded { reason: "the owner closed it".to_string() });
    r.wait_status(&b, Status::Failed);
    assert!(r.handoff(&b).failure.unwrap().contains("the owner closed it"));
}

#[test]
fn the_end_of_an_earlier_turn_is_not_taken_for_the_end_of_the_turn_a_nudge_begins() {
    let r = rig();
    r.host.give(&r.writer.id, SessionState::Idle);
    let a = r.send(&r.boss, "writer", "first");
    r.wait_status(&a, Status::Delivered); // the writer is now mid-turn
    let b = r.send(&r.boss, "writer", "second");
    quiet();
    assert_eq!(r.status(&b), Status::Sent, "the writer is mid-turn: the second waits");
    // The first turn ends at the moment the writer is looked at: the event is in the queue when the session reads as idle. It
    // fails the first hand-off, and must not be taken for the end of the turn the second begins.
    r.host.0.lock().unwrap().arm = Some((r.events.clone(), r.writer.id.clone()));
    r.wait_status(&a, Status::Failed);
    r.wait_status(&b, Status::Delivered);
    quiet();
    assert_eq!(r.status(&b), Status::Delivered, "the second hand-off is still waiting for its turn to end");
    let w = r.host.session_of_for_test(&r.writer.id);
    r.turn_ends(&w);
    r.wait_status(&b, Status::Failed);
}

#[test]
fn a_message_the_session_refuses_is_tried_again_a_few_times_and_then_the_hand_off_fails() {
    let r = rig();
    r.host.give(&r.writer.id, SessionState::Idle);
    r.host.0.lock().unwrap().send_failures = 2;
    let a = r.send(&r.boss, "writer", "one");
    r.wait_status(&a, Status::Delivered);
    wait_until("the message to go in", Duration::from_secs(10), || !r.host.sent().is_empty());
    assert_eq!(r.host.sent().len(), 1, "two refusals, then it went");
    assert_eq!(r.host.0.lock().unwrap().attempts, 3, "tried until it went, and not again");

    let r = rig();
    r.host.give(&r.writer.id, SessionState::Idle);
    r.host.0.lock().unwrap().send_failures = 100;
    let b = r.send(&r.boss, "writer", "two");
    r.wait_status(&b, Status::Failed);
    assert!(r.handoff(&b).failure.unwrap().contains("would not take the message"));
    assert!(r.host.sent().is_empty());
    assert_eq!(r.host.0.lock().unwrap().attempts, 5, "the number of tries is the one the record says");
}

#[test]
fn delivery_ends_when_stopped_or_when_the_supervisor_is_gone() {
    let r = rig();
    let (done, ended) = channel();
    let d = r.delivery.clone();
    std::thread::spawn(move || {
        d.stop();
        let _ = done.send(());
    });
    assert!(ended.recv_timeout(Duration::from_secs(5)).is_ok(), "stop returns, and the thread has ended");
    let _ = r.host.give(&r.writer.id, SessionState::Idle);
    let id = r.send(&r.boss, "writer", "after the stop");
    quiet();
    assert_eq!(r.status(&id), Status::Sent, "a stopped delivery does nothing more");
    r.delivery.stop();

    // the host dropped: the thread ends by itself
    let dir = Dir::new();
    let mut agents = AgentStore::open(&dir.path().join("agents.db")).unwrap();
    let _ = agents.create(&NewAgent { project: "C:/p".to_string(), name: "a".to_string(), backend: "claude".to_string(), model: None, role: String::new(), profile: None }).unwrap();
    let roster: Arc<dyn Roster> = Arc::new(AgentsRoster(Mutex::new(agents)));
    let store = Arc::new(Mutex::new(HandoffStore::open(&dir.path().join("handoffs.db")).unwrap()));
    let delivery = Delivery::new(store, roster);
    let host = Arc::new(FakeHost::default());
    let (_tx, rx) = channel();
    let weak: std::sync::Weak<dyn DeliveryHost> = Arc::downgrade(&(host.clone() as Arc<dyn DeliveryHost>));
    delivery.attach(weak, rx);
    drop(host);
    let (done, ended) = channel();
    std::thread::spawn(move || {
        delivery.stop();
        let _ = done.send(());
    });
    assert!(ended.recv_timeout(Duration::from_secs(5)).is_ok(), "stop returns once the thread has seen the host gone");
}

#[test]
fn what_the_last_run_left_open_is_picked_up_at_the_start_a_task_is_put_to_its_agent_and_a_delivered_one_fails() {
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
    let tester = make("tester", Some(&boss));
    let path = dir.path().join("handoffs.db");
    let (waiting, with_agent, answered) = {
        let mut store = HandoffStore::open(&path).unwrap();
        let waiting = store.send(&boss, &writer, "waiting for its agent").unwrap().id;
        let with_agent = store.send(&boss, &tester, "was with its agent").unwrap().id;
        store.mark_delivered(&with_agent).unwrap();
        let answered = store.send(&boss, &tester, "answered").unwrap().id;
        store.mark_delivered(&answered).unwrap();
        store.reply(&answered, &tester.id, "done").unwrap();
        (waiting, with_agent, answered)
    };
    // the app starts again: its sessions are gone, and delivery is attached to a supervisor that has the agents' sessions suspended or none
    let roster: Arc<dyn Roster> = Arc::new(AgentsRoster(Mutex::new(agents)));
    let store = Arc::new(Mutex::new(HandoffStore::open(&path).unwrap()));
    let delivery = Delivery::new(store, roster);
    let host = Arc::new(FakeHost::default());
    let boss_session = host.give(&boss.id, SessionState::Idle);
    host.give(&writer.id, SessionState::Idle);
    let (_events, rx) = channel();
    let weak: std::sync::Weak<dyn DeliveryHost> = Arc::downgrade(&(host.clone() as Arc<dyn DeliveryHost>));
    delivery.attach(weak, rx);
    let status = |id: &str| HandoffStore::open(&path).unwrap().get(id).unwrap().unwrap();
    wait_until("the waiting task to be put to its agent", Duration::from_secs(10), || status(&waiting).status == Status::Delivered);
    assert!(host.sent().iter().any(|(_, text)| text.contains(&waiting)));
    wait_until("the delivered one to fail", Duration::from_secs(10), || status(&with_agent).status == Status::Failed);
    assert!(status(&with_agent).failure.unwrap().contains("the app was closed before the agent answered"));
    assert_eq!(status(&answered).status, Status::Replied, "one that was answered is left as it is");
    wait_until("the sender to be told", Duration::from_secs(10), || host.sent().iter().any(|(s, text)| *s == boss_session && text.contains(&with_agent) && text.contains("failed")));
    delivery.stop();
}

#[test]
fn a_hand_off_queued_twice_is_said_once() {
    // a task found at the start that a call had also queued is one sentence in the message, not two
    let r = rig();
    r.host.give(&r.writer.id, SessionState::Running);
    let id = r.send(&r.boss, "writer", "once");
    // the same hand-off queued again through the notifier, as a start that finds it open would
    let h = r.handoff(&id);
    dream_command_lib::handoffs::tools::Notifier::handoff_sent(&*r.delivery, &h);
    quiet();
    let w = r.host.session_of_for_test(&r.writer.id);
    r.host.set(&w, SessionState::Idle);
    r.wait_status(&id, Status::Delivered);
    quiet();
    let sent = r.host.sent();
    assert_eq!(sent.len(), 1, "{sent:?}");
    assert_eq!(sent[0].1.matches(&id).count(), 2, "the sentence names the id twice (once to name it, once to read it), and there is one sentence: {}", sent[0].1);
    assert_eq!(sent[0].1.lines().count(), 1);
}

#[test]
fn a_hand_off_is_not_delivered_while_the_session_refuses_the_message_and_is_not_failed_for_a_turn_that_never_began() {
    let r = rig();
    let w = r.host.give(&r.writer.id, SessionState::Idle);
    r.host.0.lock().unwrap().send_failures = 3;
    let a = r.send(&r.boss, "writer", "one");
    wait_until("a refused try", Duration::from_secs(10), || r.host.0.lock().unwrap().attempts >= 1);
    assert_eq!(r.status(&a), Status::Sent, "the agent was told nothing: it is not delivered");
    // a turn of that session ends meanwhile (the agent was never told of this hand-off): it is not the end of a turn that began with it
    r.event(&w, EventKind::TurnEnded { ok: true, reason: None });
    r.wait_status(&a, Status::Delivered);
    assert!(r.handoff(&a).failure.is_none(), "{:?}", r.handoff(&a));
    assert_eq!(r.host.sent().len(), 1);
}

#[test]
fn a_reason_longer_than_the_store_takes_is_clipped_and_the_hand_off_still_fails() {
    let r = rig();
    r.host.give(&r.boss.id, SessionState::Idle);
    let w = r.host.give(&r.writer.id, SessionState::Idle);
    let a = r.send(&r.boss, "writer", "one");
    r.wait_status(&a, Status::Delivered);
    // the Claude backend gives a failed turn up to 1000 bytes of reason; the sentence that wraps it is longer than the store takes
    r.event(&w, EventKind::TurnEnded { ok: false, reason: Some("é".repeat(500)) });
    r.wait_status(&a, Status::Failed);
    let failure = r.handoff(&a).failure.unwrap();
    assert!(failure.len() <= 1000 && failure.starts_with("the agent's turn failed without an answer ("), "{} bytes: {failure}", failure.len());
    wait_until("the sender to be told", Duration::from_secs(10), || r.host.sent().iter().any(|(_, text)| text.contains(&a) && text.contains("failed")));
}

#[test]
fn a_session_that_cannot_be_resumed_fails_the_hand_off_once_and_is_not_tried_every_tick() {
    let r = rig();
    r.host.give(&r.boss.id, SessionState::Idle);
    r.host.give(&r.writer.id, SessionState::Suspended);
    r.host.0.lock().unwrap().resume_error = Some("the history is gone".to_string());
    let a = r.send(&r.boss, "writer", "one");
    r.wait_status(&a, Status::Failed);
    quiet();
    assert!(r.handoff(&a).failure.unwrap().contains("could not be resumed") && r.handoff(&a).failure.unwrap().contains("the history is gone"));
    assert_eq!(r.host.0.lock().unwrap().resumed.len(), 1, "one try");
}

// Owner controls (work order a05baf04, review item 31): cancel an open hand-off, retry a failed one. Retry reopens the same hand-off
// in one step that only a failed one passes, so two presses make one delivery.

#[test]
fn a_cancelled_hand_off_is_never_put_to_the_agent_and_its_sender_is_told() {
    let r = rig();
    let w = r.host.give(&r.writer.id, SessionState::Running);
    let b = r.host.give(&r.boss.id, SessionState::Idle);
    let id = r.send(&r.boss, "writer", "do the thing");
    quiet();
    assert_eq!(r.status(&id), Status::Sent);
    let cancelled = r.delivery.cancel(&id).unwrap();
    assert_eq!(cancelled.status, Status::Failed);
    assert_eq!(cancelled.failure.as_deref(), Some(dream_command_lib::handoffs::CANCELLED));
    r.host.set(&w, SessionState::Idle);
    quiet();
    let sent = r.host.sent();
    assert!(sent.iter().all(|(session, _)| session != &w), "the writer is told nothing about a cancelled hand-off: {sent:?}");
    assert!(sent.iter().any(|(session, text)| session == &b && text.contains(&id) && text.contains("failed")), "the sender is told: {sent:?}");
}

#[test]
fn only_an_open_hand_off_can_be_cancelled_and_a_late_answer_to_a_cancelled_one_is_refused() {
    let r = rig();
    r.host.give(&r.writer.id, SessionState::Idle);
    let answered = r.send(&r.boss, "writer", "first");
    r.wait_status(&answered, Status::Delivered);
    let (said, is_error) = r.call(&r.writer, "reply", json!({"id": answered, "text": "done"}));
    assert!(!is_error, "{said}");
    assert!(r.delivery.cancel(&answered).is_err(), "an answered hand-off cannot be cancelled");
    assert_eq!(r.status(&answered), Status::Replied);

    let open = r.send(&r.boss, "writer", "second");
    r.delivery.cancel(&open).unwrap();
    let (said, is_error) = r.call(&r.writer, "reply", json!({"id": open, "text": "too late"}));
    assert!(is_error, "an answer to a cancelled hand-off is refused: {said}");
    assert_eq!(r.status(&open), Status::Failed);
}

#[test]
fn retrying_a_failed_hand_off_delivers_it_once_however_many_times_it_is_pressed() {
    let r = rig();
    let w = r.host.give(&r.writer.id, SessionState::Idle);
    let id = r.send(&r.boss, "writer", "do the thing");
    r.wait_status(&id, Status::Delivered);
    r.turn_ends(&w);
    r.wait_status(&id, Status::Failed);
    assert_eq!(r.host.sent().iter().filter(|(session, text)| session == &w && text.contains(&id)).count(), 1);

    let first = r.delivery.retry(&id);
    let second = r.delivery.retry(&id);
    assert!(first.is_ok(), "{first:?}");
    assert!(second.is_err(), "the second press finds it no longer failed");
    r.wait_status(&id, Status::Delivered);
    quiet();
    assert_eq!(r.host.sent().iter().filter(|(session, text)| session == &w && text.contains(&id)).count(), 2, "one nudge for the first try and one for the retry: {:?}", r.host.sent());
    assert_eq!(r.handoff(&id).failure, None);
}

#[test]
fn an_answered_hand_off_cannot_be_retried_and_a_retry_respects_the_room_the_target_has() {
    let r = rig();
    let answered = r.send(&r.boss, "writer", "answered");
    let (said, is_error) = r.call(&r.writer, "reply", json!({"id": answered, "text": "done"}));
    assert!(!is_error, "{said}");
    assert!(r.delivery.retry(&answered).is_err(), "an answer is not undone");

    let failed = r.send(&r.boss, "writer", "failed one");
    r.delivery.cancel(&failed).unwrap();
    for n in 0..dream_command_lib::handoffs::MAX_OPEN_PER_TARGET {
        r.send(&r.boss, "writer", &format!("open {n}"));
    }
    let refused = r.delivery.retry(&failed).unwrap_err().to_string();
    assert!(refused.contains("open hand-offs"), "{refused}");
    assert_eq!(r.status(&failed), Status::Failed);
}
