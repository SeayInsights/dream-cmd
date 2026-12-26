//! The supervisor as the shipped app holds it (work order 2e5a9944): built from the app's data directory, with the real
//! Claude backend over the stand-in `claude`, the real approval gate and the real log, reached only through the functions the
//! webview's commands call.

mod support;

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use dream_command_lib::app_supervisor::{app_options, AppSupervisor, SessionError, MAX_LIVE_SESSIONS};
use dream_command_lib::commands::audit_log::log_path;
use dream_command_lib::commands::sessions::{watch_into, SessionsState};
use dream_command_lib::gate::Gate;
use dream_command_lib::gate::policy::Decision;
use dream_command_lib::supervisor::claude::{Approvals, ClaudeOptions, Settings};
use dream_command_lib::supervisor::approval::ApprovalRequest;
use dream_command_lib::supervisor::protocol::{Event, EventKind, SessionState};
use support::{count, fake_claude, pid_in, process_alive, wait_gone, wait_until, words, Dir};

const LIMIT: Duration = Duration::from_secs(30);

struct App {
    app: Slot,
    work: std::path::PathBuf,
    dir: Dir,
}

/// The app of a test, which can be closed and opened again: the old one is dropped before the new one opens, as the end of the app is what lets go of the session log (a second supervisor on one log is refused).
struct Slot(Option<AppSupervisor>);

impl std::ops::Deref for Slot {
    type Target = AppSupervisor;
    fn deref(&self) -> &AppSupervisor {
        self.0.as_ref().expect("the app is closed")
    }
}

impl Slot {
    fn close(&mut self) {
        drop(self.0.take());
    }
    fn reopen(&mut self, open: impl FnOnce() -> AppSupervisor) {
        self.close();
        self.0 = Some(open());
    }
}

fn open_in(dir: &Path, asking: bool) -> Result<AppSupervisor, SessionError> {
    let options = ClaudeOptions { program: fake_claude(), approvals: if asking { Approvals::AskHost } else { Approvals::Refuse }, ..ClaudeOptions::default() };
    AppSupervisor::open(dir, options, Arc::new(Gate::new(dir)))
}

fn app_limited(max: usize) -> App {
    let mut a = app(false);
    a.app.reopen(|| open_in(a.dir.path(), false).unwrap().limited_to(max));
    a
}

fn app(asking: bool) -> App {
    let dir = Dir::new();
    let work = dir.path().join("work");
    std::fs::create_dir(&work).unwrap();
    App { app: Slot(Some(open_in(dir.path(), asking).unwrap())), work, dir }
}

impl App {
    fn start(&self) -> String {
        self.app.start(&self.work.to_string_lossy()).unwrap().session_id
    }

    fn wait_log(&self, id: &str, what: &str, done: impl Fn(&[Event]) -> bool) -> Vec<Event> {
        let mut last = Vec::new();
        wait_until(what, LIMIT, || {
            last = self.app.replay(id, 0).unwrap();
            done(&last)
        });
        last
    }

    fn say(&self, id: &str, text: &str) -> String {
        let before = count(&self.app.replay(id, 0).unwrap(), "turn_ended");
        self.app.send(id, text).unwrap();
        let log = self.wait_log(id, "the turn to end", |l| count(l, "turn_ended") > before);
        words(&log[log.iter().rposition(|e| matches!(e.kind, EventKind::MessageSent { .. })).unwrap()..])
    }

    fn audit(&self) -> String {
        std::fs::read_to_string(log_path(self.dir.path())).unwrap_or_default()
    }
}

#[test]
fn thread_command_sends_only_to_member_in_workspace() {
    let a = app(false);
    let cwd = a.work.to_string_lossy().to_string();
    let other = a.dir.path().join("other-workspace");
    std::fs::create_dir(&other).unwrap();
    let alpha = a.app.create_agent(&cwd, "Alpha", "claude", None, "plans").unwrap();
    let beta = a.app.create_agent(&cwd, "Beta", "claude", None, "builds").unwrap();
    let foreign = a.app.create_agent(&other.to_string_lossy(), "Foreign", "claude", None, "elsewhere").unwrap();
    let thread = a.app.create_thread(&cwd, "One workspace conversation").unwrap();
    assert_eq!(a.app.list_threads(&cwd).unwrap(), vec![thread.clone()]);
    assert!(a.app.list_threads(&other.to_string_lossy()).unwrap().is_empty());
    assert_eq!(a.app.send_thread_message(&thread.thread_id, &cwd, &foreign.id, "do work").unwrap_err().code, "wrong_workspace");
    assert_eq!(a.app.thread_events(&thread.thread_id, &other.to_string_lossy(), 0, None).unwrap_err().code, "wrong_workspace");

    let first = a.app.send_thread_message(&thread.thread_id, &cwd, &alpha.id, "say alpha").unwrap();
    assert!(first.created_session);
    a.wait_log(&first.session_id, "Alpha's turn", |events| events.iter().any(|e| matches!(e.kind, EventKind::TurnEnded { .. })));
    let second = a.app.send_thread_message(&thread.thread_id, &cwd, &beta.id, "say beta").unwrap();
    assert!(second.created_session);
    a.wait_log(&second.session_id, "Beta's turn", |events| events.iter().any(|e| matches!(e.kind, EventKind::TurnEnded { .. })));
    let again = a.app.send_thread_message(&thread.thread_id, &cwd, &alpha.id, "say again").unwrap();
    assert_eq!(again.session_id, first.session_id);
    assert!(!again.created_session);
    a.wait_log(&first.session_id, "the third turn to end", |events| count(events, "turn_ended") == 2);
    let rows = a.app.thread_events(&thread.thread_id, &cwd, 0, None).unwrap();
    let addressed: Vec<_> = rows.iter().filter_map(|row| match &row.event.kind {
        EventKind::MessageSent { text, .. } => Some((row.event.session_id.as_str(), text.as_str())),
        _ => None,
    }).collect();
    assert_eq!(addressed, vec![(first.session_id.as_str(), "say alpha"), (second.session_id.as_str(), "say beta"), (first.session_id.as_str(), "say again")]);
    let members = a.app.thread_members(&thread.thread_id, &cwd, None).unwrap();
    assert_eq!(members.len(), 2);
    assert!(members.iter().any(|member| member.session_id == first.session_id));
    assert!(members.iter().any(|member| member.session_id == second.session_id));
    assert_eq!(a.app.thread_events(&thread.thread_id, &cwd, rows.last().unwrap().id, None).unwrap().len(), 0);
}

#[test]
fn a_running_thread_agent_can_be_interrupted_then_replied_to_without_a_second_session() {
    let a = app(false);
    let cwd = a.work.to_string_lossy().to_string();
    let agent = a.app.create_agent(&cwd, "Builder", "claude", None, "builds").unwrap();
    let thread = a.app.create_thread(&cwd, "A shared conversation").unwrap();
    let first = a.app.send_thread_message(&thread.thread_id, &cwd, &agent.id, "hang").unwrap();
    a.wait_log(&first.session_id, "the turn to be running", |events| words(events).contains("working"));

    assert_eq!(a.app.send_thread_message(&thread.thread_id, &cwd, &agent.id, "say reply delivered").unwrap_err().code, "agent_busy");
    assert_eq!(count(&a.app.replay(&first.session_id, 0).unwrap(), "message_sent"), 1, "a busy refusal never records the draft as sent");
    let interrupted = a.app.interrupt(&first.session_id).unwrap();
    assert!(matches!(interrupted[0].kind, EventKind::Interrupted {}));
    a.wait_log(&first.session_id, "the interrupted turn to end", |events| count(events, "turn_ended") == 1);

    let reply = a.app.send_thread_message(&thread.thread_id, &cwd, &agent.id, "say reply delivered").unwrap();
    assert_eq!(reply.session_id, first.session_id);
    assert!(!reply.created_session);
    a.wait_log(&first.session_id, "the reply turn to end", |events| count(events, "turn_ended") == 2);
    let addressed: Vec<_> = a.app.thread_events(&thread.thread_id, &cwd, 0, None).unwrap().iter().filter_map(|row| match &row.event.kind {
        EventKind::MessageSent { text, .. } => Some(text.clone()),
        _ => None,
    }).collect();
    assert_eq!(addressed, ["hang", "say reply delivered"]);
    assert_eq!(a.app.thread_members(&thread.thread_id, &cwd, None).unwrap().len(), 1);
}

#[test]
fn thread_commands_recheck_folder_scope_and_validity() {
    let a = app(false);
    let cwd = a.work.to_string_lossy().to_string();
    let other = a.dir.path().join("other-workspace");
    std::fs::create_dir(&other).unwrap();
    let other_cwd = other.to_string_lossy().to_string();
    let agent = a.app.create_agent(&cwd, "Local", "claude", None, "works here").unwrap();
    let foreign = a.app.create_agent(&other_cwd, "Foreign", "claude", None, "works elsewhere").unwrap();
    let thread = a.app.create_thread(&cwd, "One folder only").unwrap();

    assert!(a.app.list_threads(&other_cwd).unwrap().is_empty());
    assert_eq!(a.app.thread_members(&thread.thread_id, &other_cwd, None).unwrap_err().code, "wrong_workspace");
    assert_eq!(a.app.thread_events(&thread.thread_id, &other_cwd, 0, None).unwrap_err().code, "wrong_workspace");
    assert_eq!(a.app.attach_thread_session(&thread.thread_id, &other_cwd, "missing").unwrap_err().code, "wrong_workspace");
    assert_eq!(a.app.send_thread_message(&thread.thread_id, &other_cwd, &foreign.id, "cross-folder").unwrap_err().code, "wrong_workspace");

    // A folder that was valid when the conversation was selected may later disappear. Every
    // command checks the supplied folder again before it can read or start a session.
    let moved = a.dir.path().join("moved-workspace");
    std::fs::rename(&a.work, &moved).unwrap();
    assert_eq!(a.app.list_threads(&cwd).unwrap_err().code, "bad_folder");
    assert_eq!(a.app.create_thread(&cwd, "stale folder").unwrap_err().code, "bad_folder");
    assert_eq!(a.app.thread_members(&thread.thread_id, &cwd, None).unwrap_err().code, "bad_folder");
    assert_eq!(a.app.thread_events(&thread.thread_id, &cwd, 0, None).unwrap_err().code, "bad_folder");
    assert_eq!(a.app.attach_thread_session(&thread.thread_id, &cwd, "missing").unwrap_err().code, "bad_folder");
    assert_eq!(a.app.send_thread_message(&thread.thread_id, &cwd, &agent.id, "stale-folder").unwrap_err().code, "bad_folder");
    std::fs::rename(&moved, &a.work).unwrap();
    assert_eq!(a.app.list_threads(&cwd).unwrap(), vec![thread]);
    assert!(a.app.list().unwrap().is_empty(), "the rejected send did not start a session");
}

#[test]
fn a_session_started_in_the_app_replies_and_is_found_suspended_and_resumable_after_a_restart() {
    let mut a = app(false);
    let id = a.start();
    assert_eq!(a.say(&id, "say hello brave world"), "hello brave world ");
    let listed = a.app.list().unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!((listed[0].session_id.as_str(), listed[0].backend.as_str(), listed[0].state), (id.as_str(), "claude", SessionState::Idle));

    // the app is closed and opened again on the same data directory
    a.app.shutdown();
    a.app.reopen(|| open_in(a.dir.path(), false).unwrap());
    let listed = a.app.list().unwrap();
    assert_eq!(listed.len(), 1, "the session survives the restart");
    assert_eq!(listed[0].state, SessionState::Suspended, "no process outlived the app");
    let log = a.app.replay(&id, 0).unwrap();
    assert_eq!(words(&log), "hello brave world ", "what was said is still in the log");
    let sent: Vec<_> = log.iter().filter_map(|e| match &e.kind {
        EventKind::MessageSent { from, text } => Some((from.as_str(), text.as_str())),
        _ => None,
    }).collect();
    assert_eq!(sent, [("owner", "say hello brave world")], "a message typed in the app is from the owner");

    a.app.resume(&id).unwrap();
    assert_eq!(a.say(&id, "say again"), "again ");
}

#[test]
fn the_folder_of_a_session_is_kept_in_one_form_and_a_folder_that_cannot_be_used_is_refused() {
    let a = app(false);
    std::fs::create_dir(a.work.join("sub")).unwrap();
    let plain = a.app.start(&a.work.to_string_lossy()).unwrap().cwd;
    let dotted = a.app.start(&format!("{}{}.", a.work.display(), std::path::MAIN_SEPARATOR)).unwrap().cwd;
    let around = a.app.start(&a.work.join("sub").join("..").to_string_lossy()).unwrap().cwd;
    assert_eq!(plain, dotted, "a folder with a trailing `.` is the same folder");
    assert_eq!(plain, around, "a folder reached through `..` is the same folder");
    // a plain trailing separator, and (the file system of Windows and macOS ignores case) the same path in capitals
    let trailing = a.app.start(&format!("{}{}", a.work.display(), std::path::MAIN_SEPARATOR)).unwrap().cwd;
    assert_eq!(plain, trailing, "a folder with a trailing separator is the same folder");
    let mut started = 4;
    if cfg!(windows) {
        let capitals = a.app.start(&a.work.to_string_lossy().to_uppercase()).unwrap().cwd;
        assert_eq!(plain, capitals, "a folder given in capitals is the same folder, kept in the form the disk has");
        started += 1;
    }
    assert!(!plain.contains(".."), "{plain}");
    assert!(!plain.starts_with(r"\\?\"), "{plain}");
    let log = a.app.list().unwrap();
    assert!(log.iter().all(|s| s.cwd == plain), "the log keeps the one form: {log:?}");

    let file = a.work.join("a-file.txt");
    std::fs::write(&file, "x").unwrap();
    for (what, folder) in [("a folder that is not there", a.work.join("missing").to_string_lossy().to_string()), ("a file", file.to_string_lossy().to_string()), ("nothing", String::new()), ("blanks", "   ".to_string())] {
        let refused = a.app.start(&folder).expect_err(what);
        assert_eq!(refused.code, "bad_folder", "{what}: {refused}");
    }
    assert_eq!(a.app.list().unwrap().len(), started, "a refused start leaves no session behind");
}

#[test]
fn a_call_the_supervisor_refuses_says_why_by_a_code_and_in_words() {
    let a = app(false);
    let unknown = a.app.send("nobody", "hi").unwrap_err();
    assert_eq!(unknown.code, "unknown_session");
    assert!(!unknown.message.is_empty());
    let id = a.start();
    let not_waiting = a.app.answer(&id, "fake-req-1", true).unwrap_err();
    assert_eq!(not_waiting.code, "wrong_state", "{not_waiting}");
    a.app.end(&id).unwrap();
    let after = a.app.send(&id, "hi").unwrap_err();
    assert_eq!(after.code, "wrong_state", "{after}");
}

#[test]
fn the_events_handed_to_the_window_are_the_log_s_in_order_and_stop_when_the_forwarder_stops() {
    let a = app(false);
    let seen = Arc::new(Mutex::new(Vec::<Event>::new()));
    let sink = seen.clone();
    let mut forwarder = a.app.forward_events(move |event| sink.lock().unwrap().push(event));
    let id = a.start();
    a.say(&id, "say one two three");
    let log = a.app.replay(&id, 0).unwrap();
    wait_until("the events to arrive", LIMIT, || seen.lock().unwrap().len() >= log.len());
    assert_eq!(*seen.lock().unwrap(), log, "every event, once, in the log's order, with no gaps");

    forwarder.stop();
    let before = seen.lock().unwrap().len();
    a.say(&id, "say four");
    assert_eq!(seen.lock().unwrap().len(), before, "a stopped forwarder hands over nothing more");
}

#[test]
fn a_watch_hands_the_window_every_event_after_it_began_in_order_and_once() {
    let dir = Dir::new();
    let work = dir.path().join("work");
    std::fs::create_dir(&work).unwrap();
    let supervisor = Arc::new(open_in(dir.path(), false).unwrap());
    let state = SessionsState::new();
    state.install(Ok(supervisor.clone()));
    let seen = Arc::new(Mutex::new(Vec::<Event>::new()));
    let sink = seen.clone();
    state.watch(move |event| sink.lock().unwrap().push(event)).unwrap();

    let id = supervisor.start(&work.to_string_lossy()).unwrap().session_id;
    supervisor.send(&id, "say one two").unwrap();
    wait_until("the reply", LIMIT, || supervisor.replay(&id, 0).unwrap().iter().any(|e| matches!(e.kind, EventKind::TurnEnded { .. })));
    let log = supervisor.replay(&id, 0).unwrap();
    wait_until("the events to arrive", LIMIT, || seen.lock().unwrap().len() >= log.len());
    assert_eq!(*seen.lock().unwrap(), log, "the session's whole log, from its first event, once each, in the log's order");
    state.stop();
}

#[test]
fn a_second_watch_ends_the_first_so_a_reloaded_page_leaves_no_second_feed() {
    let dir = Dir::new();
    let work = dir.path().join("work");
    std::fs::create_dir(&work).unwrap();
    let supervisor = Arc::new(open_in(dir.path(), false).unwrap());
    let state = SessionsState::new();
    state.install(Ok(supervisor.clone()));
    let first = Arc::new(Mutex::new(Vec::<Event>::new()));
    let second = Arc::new(Mutex::new(Vec::<Event>::new()));
    let (f, s) = (first.clone(), second.clone());
    state.watch(move |event| f.lock().unwrap().push(event)).unwrap();
    state.watch(move |event| s.lock().unwrap().push(event)).unwrap();

    let id = supervisor.start(&work.to_string_lossy()).unwrap().session_id;
    wait_until("the second feed to get the start", LIMIT, || !second.lock().unwrap().is_empty());
    assert!(second.lock().unwrap().iter().any(|e| e.session_id == id));
    assert!(first.lock().unwrap().is_empty(), "the first feed was ended and hears nothing");
    state.stop();
}

#[test]
fn a_watch_with_no_supervisor_says_why_and_a_stopped_state_hands_over_nothing_more() {
    let none = SessionsState::new();
    let why = none.watch(|_| {}).unwrap_err();
    assert_eq!(why.code, "log_unavailable", "{why}");
    let broken = SessionsState::new();
    broken.install(Err(SessionError::new("log_unavailable", "the sessions log cannot be opened")));
    let why = broken.watch(|_| {}).unwrap_err();
    assert_eq!(why.message, "the sessions log cannot be opened");

    let dir = Dir::new();
    let work = dir.path().join("work");
    std::fs::create_dir(&work).unwrap();
    let supervisor = Arc::new(open_in(dir.path(), false).unwrap());
    let state = SessionsState::new();
    state.install(Ok(supervisor.clone()));
    let seen = Arc::new(Mutex::new(Vec::<Event>::new()));
    let sink = seen.clone();
    state.watch(move |event| sink.lock().unwrap().push(event)).unwrap();
    state.stop();
    let before = seen.lock().unwrap().len();
    let _ = supervisor.start(&work.to_string_lossy());
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(seen.lock().unwrap().len(), before, "a stopped state hands over nothing more");
}

// What the watch command does, run with a channel that collects what is sent down it. The other watch tests call
// `SessionsState::watch` with a closure of their own, so they cannot tell if the events are handed to the window's channel.
#[test]
fn the_watch_command_sends_the_window_every_event_down_its_channel_as_the_log_holds_it() {
    use tauri::ipc::{Channel, InvokeResponseBody};
    let dir = Dir::new();
    let work = dir.path().join("work");
    std::fs::create_dir(&work).unwrap();
    let supervisor = Arc::new(open_in(dir.path(), false).unwrap());
    let state = SessionsState::new();
    state.install(Ok(supervisor.clone()));

    let received = Arc::new(Mutex::new(Vec::<String>::new()));
    let sink = received.clone();
    let channel: Channel<Event> = Channel::new(move |body| {
        if let InvokeResponseBody::Json(json) = body {
            sink.lock().unwrap().push(json);
        }
        Ok(())
    });
    watch_into(&state, channel).unwrap();

    let id = supervisor.start(&work.to_string_lossy()).unwrap().session_id;
    supervisor.send(&id, "say one two").unwrap();
    wait_until("the turn to end", LIMIT, || supervisor.replay(&id, 0).unwrap().iter().any(|e| matches!(e.kind, EventKind::TurnEnded { .. })));
    let log = supervisor.replay(&id, 0).unwrap();
    wait_until("every event to reach the channel", LIMIT, || received.lock().unwrap().len() >= log.len());

    let sent: Vec<serde_json::Value> = received.lock().unwrap().iter().map(|json| serde_json::from_str(json).unwrap()).collect();
    let held: Vec<serde_json::Value> = log.iter().map(|event| serde_json::to_value(event).unwrap()).collect();
    assert_eq!(sent, held, "the window gets what the log holds, in order and once");
    assert_eq!(sent[0]["kind"]["type"], "session_started", "the shape the page reads: {}", sent[0]);
    state.stop();
}

#[test]
fn a_channel_that_refuses_what_is_sent_down_it_does_not_stop_the_sessions_or_the_other_events() {
    use tauri::ipc::{Channel, InvokeResponseBody};
    let dir = Dir::new();
    let work = dir.path().join("work");
    std::fs::create_dir(&work).unwrap();
    let supervisor = Arc::new(open_in(dir.path(), false).unwrap());
    let state = SessionsState::new();
    state.install(Ok(supervisor.clone()));
    let tried = Arc::new(Mutex::new(0usize));
    let counter = tried.clone();
    // a page that is gone: every send is refused
    let channel: Channel<Event> = Channel::new(move |_: InvokeResponseBody| {
        *counter.lock().unwrap() += 1;
        Err(tauri::Error::WebviewNotFound)
    });
    watch_into(&state, channel).unwrap();
    let id = supervisor.start(&work.to_string_lossy()).unwrap().session_id;
    supervisor.send(&id, "say one two").unwrap();
    wait_until("the turn to end", LIMIT, || supervisor.replay(&id, 0).unwrap().iter().any(|e| matches!(e.kind, EventKind::TurnEnded { .. })));
    let log = supervisor.replay(&id, 0).unwrap();
    wait_until("every event to be tried on the channel", LIMIT, || *tried.lock().unwrap() >= log.len());
    assert_eq!(*tried.lock().unwrap(), log.len(), "each event is still tried once, a refusal does not end the feed");
    state.stop();
}

#[test]
fn the_watch_command_says_why_when_there_is_no_supervisor() {
    use tauri::ipc::{Channel, InvokeResponseBody};
    let state = SessionsState::new();
    state.install(Err(SessionError::new("log_unavailable", "the sessions log cannot be opened")));
    let sent = Arc::new(Mutex::new(0usize));
    let count_sent = sent.clone();
    let channel: Channel<Event> = Channel::new(move |body: InvokeResponseBody| {
        let _ = body;
        *count_sent.lock().unwrap() += 1;
        Ok(())
    });
    let why = watch_into(&state, channel).unwrap_err();
    assert_eq!((why.code.as_str(), why.message.as_str()), ("log_unavailable", "the sessions log cannot be opened"));
    assert_eq!(*sent.lock().unwrap(), 0);
}

#[test]
fn shutting_down_ends_the_process_of_a_session_and_leaves_it_to_resume() {
    let mut a = app(false);
    let id = a.start();
    let pid = pid_in(&a.say(&id, "pid"), "pid=");
    assert!(process_alive(pid));
    a.app.shutdown();
    wait_gone(pid);
    a.app.reopen(|| open_in(a.dir.path(), false).unwrap());
    a.app.resume(&id).unwrap();
    let again = pid_in(&a.say(&id, "pid"), "pid=");
    assert_ne!(again, pid, "a new process continues the session");
}

#[test]
fn with_no_rules_file_the_default_profile_lets_a_read_through_and_puts_a_command_to_the_owner() {
    let a = app(true);
    let id = a.start();

    // a read is decided by the gate: nobody is asked, and the decision is in the supervisor's log and in the audit log
    a.app.send(&id, "ask Read").unwrap();
    let log = a.wait_log(&id, "the turn to end", |l| count(l, "turn_ended") == 1);
    let decided: Vec<_> = log.iter().filter_map(|e| match &e.kind {
        EventKind::ApprovalDecided { allow, by, audit_unavailable, .. } => Some((*allow, by.clone(), *audit_unavailable)),
        _ => None,
    }).collect();
    assert_eq!(decided.len(), 1, "{decided:?}");
    assert!(decided[0].0 && decided[0].1.contains("reviewer") && !decided[0].2, "{decided:?}");
    assert!(a.audit().contains("approval.request") && a.audit().contains("allow"), "{}", a.audit());

    // a command is put to the owner, who answers in the app
    a.app.send(&id, "ask Bash").unwrap();
    let log = a.wait_log(&id, "the request to wait for the owner", |l| count(l, "approval_requested") == 2);
    let (request_id, tool) = log.iter().rev().find_map(|e| match &e.kind {
        EventKind::ApprovalRequested { request_id, tool, .. } => Some((request_id.clone(), tool.clone())),
        _ => None,
    }).expect("the request");
    assert_eq!(tool, "Bash");
    assert_eq!(count(&log, "approval_decided"), 1, "the gate decided only the read: the command waits for the owner");
    assert_eq!(a.app.list().unwrap()[0].state, SessionState::WaitingApproval);
    let before = a.audit().lines().count();

    a.app.answer(&id, &request_id, true).unwrap();
    let log = a.wait_log(&id, "the second turn to end", |l| count(l, "turn_ended") == 2);
    assert!(words(&log).ends_with("ran Bash input=echo hi"), "{}", words(&log));
    assert!(a.audit().lines().count() > before, "the owner's answer is in the audit log: {}", a.audit());
}

#[test]
fn what_the_owner_refuses_is_refused_and_does_not_run() {
    let a = app(true);
    let id = a.start();
    a.app.send(&id, "ask Bash").unwrap();
    let log = a.wait_log(&id, "the request to wait for the owner", |l| count(l, "approval_requested") == 1);
    let request_id = log.iter().find_map(|e| match &e.kind {
        EventKind::ApprovalRequested { request_id, .. } => Some(request_id.clone()),
        _ => None,
    }).unwrap();
    a.app.answer(&id, &request_id, false).unwrap();
    let log = a.wait_log(&id, "the turn to end", |l| count(l, "turn_ended") == 1);
    assert!(words(&log).starts_with("refused Bash"), "{}", words(&log));
    assert!(!words(&log).contains("ran Bash"), "{}", words(&log));
}

#[test]
fn an_interrupt_ends_the_turn_that_runs_and_not_the_session() {
    let a = app(false);
    let id = a.start();
    a.app.send(&id, "hang").unwrap();
    a.wait_log(&id, "the turn to be running", |l| words(l).contains("working"));
    let interrupted = a.app.interrupt(&id).unwrap();
    assert!(matches!(interrupted[0].kind, EventKind::Interrupted {}), "{interrupted:?}");
    let log = a.wait_log(&id, "the aborted turn to end", |l| count(l, "turn_ended") == 1);
    assert!(matches!(log.last().unwrap().kind, EventKind::TurnEnded { ok: false, .. }), "{:?}", log.last());
    assert_eq!(a.app.list().unwrap()[0].state, SessionState::Idle, "the session goes on");
    assert_eq!(a.say(&id, "say still here"), "still here ");
}

#[test]
fn a_replay_gives_the_events_after_the_number_asked_and_refuses_a_number_no_log_can_reach() {
    let a = app(false);
    let id = a.start();
    a.say(&id, "say one two");
    let all = a.app.replay(&id, 0).unwrap();
    assert!(all.len() >= 4, "{all:?}");
    let later = a.app.replay(&id, 2).unwrap();
    assert_eq!(later, all[2..], "only what came after the second event");
    assert!(a.app.replay(&id, all.len() as u64).unwrap().is_empty(), "nothing is after the last event");
    for past in [u64::MAX, i64::MAX as u64 + 1] {
        let refused = a.app.replay(&id, past).unwrap_err();
        assert_eq!(refused.code, "bad_request", "{past}: {refused}");
    }
    assert_eq!(a.app.replay(&id, i64::MAX as u64).unwrap(), [], "the largest number a log can hold is a valid, empty question");
}

#[test]
fn no_more_than_the_limit_of_sessions_are_live_and_an_ended_one_makes_room() {
    assert_eq!(MAX_LIVE_SESSIONS, 16, "the window is held to what the terminal is held to");
    let a = app_limited(2);
    let first = a.start();
    let second = a.start();
    let refused = a.app.start(&a.work.to_string_lossy()).unwrap_err();
    assert_eq!(refused.code, "too_many_sessions", "{refused}");
    assert_eq!(a.app.list().unwrap().len(), 2, "a refused start leaves nothing behind");
    a.app.end(&first).unwrap();
    let third = a.start();
    assert_ne!(third, second);
    let live = a.app.list().unwrap().into_iter().filter(|s| s.state != SessionState::Ended).count();
    assert_eq!(live, 2);
}

#[test]
fn the_app_s_own_constructor_holds_it_to_sixteen_live_sessions() {
    let dir = Dir::new();
    let work = dir.path().join("work");
    std::fs::create_dir(&work).unwrap();
    let app = AppSupervisor::open_in_app_with(dir.path(), fake_claude()).unwrap();
    for _ in 0..MAX_LIVE_SESSIONS {
        app.start(&work.to_string_lossy()).unwrap();
    }
    let refused = app.start(&work.to_string_lossy()).unwrap_err();
    assert_eq!(refused.code, "too_many_sessions", "{refused}");
    assert_eq!(app.list().unwrap().len(), MAX_LIVE_SESSIONS, "a refused start leaves nothing behind");
}

#[test]
fn a_session_that_runs_or_is_suspended_is_live_for_the_limit() {
    // running: both sessions are in the middle of a turn
    let a = app_limited(2);
    let first = a.start();
    let second = a.start();
    for id in [&first, &second] {
        a.app.send(id, "hang").unwrap();
        a.wait_log(id, "the turn to be running", |l| words(l).contains("working"));
    }
    assert!(a.app.list().unwrap().iter().all(|s| s.state == SessionState::Running));
    assert_eq!(a.app.start(&a.work.to_string_lossy()).unwrap_err().code, "too_many_sessions", "a session at work is live");

    // suspended: after a restart the sessions have no process, and are still sessions the owner holds
    let mut b = app_limited(1);
    let id = b.start();
    b.app.shutdown();
    b.app.reopen(|| open_in(b.dir.path(), false).unwrap().limited_to(1));
    assert_eq!(b.app.list().unwrap()[0].state, SessionState::Suspended);
    assert_eq!(b.app.start(&b.work.to_string_lossy()).unwrap_err().code, "too_many_sessions", "a suspended session is counted");
    b.app.end(&id).unwrap();
    b.start();
}

#[test]
fn starts_made_at_the_same_time_cannot_both_pass_the_limit() {
    // Every start waits at a barrier and is let go with the others, and the whole is done on forty fresh apps (three apps missed the race about one time in three, forty make that a chance of about one in millions): without the lock
    // the count of one start is made before the session of another is in the log, so more than the limit pass.
    for _ in 0..40 {
        let a = app_limited(3);
        let folder = a.work.to_string_lossy().to_string();
        let barrier = std::sync::Barrier::new(16);
        let results: Vec<Result<_, SessionError>> = std::thread::scope(|s| {
            let tasks: Vec<_> = (0..16).map(|_| s.spawn(|| { barrier.wait(); a.app.start(&folder) })).collect();
            tasks.into_iter().map(|t| t.join().unwrap()).collect()
        });
        let started = results.iter().filter(|r| r.is_ok()).count();
        assert_eq!(started, 3, "{:?}", results.iter().map(|r| r.as_ref().map(|s| s.session_id.clone())).collect::<Vec<_>>());
        assert!(results.iter().filter_map(|r| r.as_ref().err()).all(|e| e.code == "too_many_sessions"));
        assert_eq!(a.app.list().unwrap().len(), 3);
    }
}

#[test]
fn the_app_s_own_constructor_gives_sessions_the_approvals_the_gate_and_the_settings_the_decision_names() {
    let options = app_options(fake_claude());
    assert_eq!(options.approvals, Approvals::AskHost, "the CLI asks this host for what it would put to a person");
    assert_eq!(options.settings, Settings::Owner, "the owner's own settings apply");
    assert!(options.trusted_folders.is_empty(), "no folder is trusted, so no folder's own settings are read");

    // the constructor the app calls, with the stand-in for the program: its gate decides under the data directory it was given
    let dir = Dir::new();
    let work = dir.path().join("work");
    std::fs::create_dir(&work).unwrap();
    let app = AppSupervisor::open_in_app_with(dir.path(), fake_claude()).unwrap();
    let id = app.start(&work.to_string_lossy()).unwrap().session_id;
    app.send(&id, "ask Read").unwrap();
    wait_until("the gate's decision", LIMIT, || count(&app.replay(&id, 0).unwrap(), "approval_decided") == 1);
    let audit = std::fs::read_to_string(log_path(dir.path())).unwrap_or_default();
    assert!(audit.contains("approval.request") && audit.contains("allow"), "the gate under the app's data directory recorded it: {audit}");
    app.shutdown();
}

#[test]
fn the_app_opens_without_sessions_and_says_why_when_its_log_cannot_be_opened() {
    let dir = Dir::new();
    // a file where the sessions folder must be
    std::fs::write(dir.path().join("sessions"), "not a folder").unwrap();
    let why = match open_in(dir.path(), false) {
        Err(why) => why,
        Ok(_) => panic!("a supervisor was made with no place for its log"),
    };
    assert_eq!(why.code, "log_unavailable");
    assert!(why.message.contains("sessions"), "{why}");
}

/// The code lines of a source file: what is not a comment.
fn code_of(path: &str) -> String {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let text = std::fs::read_to_string(root.join(path)).unwrap_or_else(|e| panic!("{path}: {e}"));
    text.lines().filter(|l| !l.trim_start().starts_with("//")).collect::<Vec<_>>().join("\n")
}

#[test]
fn the_webview_has_no_way_to_send_supervisor_text_or_to_allow_always() {
    // ADR 0019: a command that wrapped the supervisor's text entry point would let a script in the webview grant "allow always"
    // with the scope of the user. This reads the code, not the behaviour: it is a guard against adding the way, not a proof.
    for path in ["src/lib.rs", "src/commands/sessions.rs", "src/commands/agents.rs", "src/commands/handoffs.rs", "src/app_supervisor.rs"] {
        let code = code_of(path);
        for word in ["handle_json", "AllowAlways", "allow_always", "AlwaysScope", "Loopback"] {
            assert!(!code.contains(word), "{path} mentions {word}");
        }
    }
    let commands = code_of("src/commands/sessions.rs");
    let handlers: Vec<&str> = commands.lines().filter_map(|l| l.trim().strip_prefix("pub async fn ")).filter_map(|l| l.split('(').next()).collect();
    assert_eq!(handlers, ["session_list", "session_start", "session_dispatch", "session_send", "session_interrupt", "session_answer", "session_end", "session_resume", "session_replay", "thread_list", "thread_create", "thread_delete", "thread_members", "thread_events", "thread_attach", "thread_send", "session_watch"]);
    let lib = code_of("src/lib.rs");
    for name in handlers {
        assert!(lib.contains(&format!("{name},")), "{name} is not registered in lib.rs");
    }
}

/// The arguments of the `nth` time (1, 2, ...) the stand-in `claude` was started in `folder`: it writes them down once it is running,
/// so this waits until that many starts are written.
fn start_args(folder: &Path, nth: usize) -> String {
    let path = folder.join(".fake-claude").join("starts.log");
    let mut lines = Vec::new();
    wait_until(&format!("the stand-in to write down start {nth}"), LIMIT, || {
        lines = std::fs::read_to_string(&path).unwrap_or_default().lines().map(str::to_string).collect();
        lines.len() >= nth
    });
    lines[nth - 1].clone()
}

/// The arguments of the `nth` start as the list the stand-in was given: one entry for each argument, whatever is written in it.
fn argv_of(folder: &Path, nth: usize) -> Vec<String> {
    let path = folder.join(".fake-claude").join("starts-argv.log");
    let mut lines = Vec::new();
    wait_until(&format!("the stand-in to write down the arguments of start {nth}"), LIMIT, || {
        lines = std::fs::read_to_string(&path).unwrap_or_default().lines().map(str::to_string).collect();
        lines.len() >= nth
    });
    serde_json::from_str(&lines[nth - 1]).unwrap()
}

fn model_in(args: &str) -> Option<String> {
    args.split(' ').collect::<Vec<_>>().windows(2).find(|w| w[0] == "--model").map(|w| w[1].to_string())
}

#[test]
fn an_agents_session_resumed_after_the_app_was_opened_again_runs_the_cli_on_the_agents_model() {
    let mut a = app(false);
    let project = a.work.to_string_lossy().to_string();
    let writer = a.app.create_agent(&project, "writer", "claude", Some("Claude-Opus-5-5[1m]/x:y"), "").unwrap();
    let started = a.app.start_agent(&writer.id).unwrap();
    let first = start_args(&a.work, 1);
    assert_eq!(model_in(&first).as_deref(), Some("Claude-Opus-5-5[1m]/x:y"));
    assert!(!first.contains("--resume"), "{first}");
    let pid = pid_in(&a.say(&started.session_id, "pid"), "pid=");
    a.app.shutdown();
    wait_gone(pid);
    a.app.reopen(|| open_in(a.dir.path(), false).unwrap());
    a.app.resume(&started.session_id).unwrap();
    // the CLI is asked first whether the conversation exists (a probe, which names no model: the model does not decide that),
    // and then started on it: the third line the stand-in wrote down
    assert!(!start_args(&a.work, 2).contains("--model"), "the probe names no model");
    let second = start_args(&a.work, 3);
    assert!(second.contains("--resume"), "the start continues the session: {second}");
    assert_eq!(model_in(&second).as_deref(), Some("Claude-Opus-5-5[1m]/x:y"), "the resumed session runs on the agent's model: {second}");
    let listed = a.app.list().unwrap().into_iter().find(|s| s.session_id == started.session_id).unwrap();
    assert_eq!((listed.agent_id.as_deref(), listed.model.as_deref()), (Some(writer.id.as_str()), Some("Claude-Opus-5-5[1m]/x:y")), "still the agent's session after the reopen");
}

/// A text of instructions as awkward as one can be and as long as one may be (8000 bytes, the limit): over several lines, blanks at both
/// ends, a tab, a line that starts with a dash, quotes, a variable-looking word, non-ASCII. `tag` tells two such texts apart.
fn awkward_instructions(tag: &str) -> String {
    let head = format!("\n  {tag}: spaces at both ends  \n\n\t- a tabbed line that starts with a dash\n\"quoted\" 'single' %PATH% \u{e9}\u{20ac}\n");
    let tail = "last line \n";
    let mut fill = "a long line of text, ".repeat(400);
    fill.truncate(8000 - head.len() - tail.len());
    let text = format!("{head}{fill}{tail}");
    assert_eq!(text.len(), 8000, "the text is the longest one may be");
    text
}

/// The longest text of instructions there can be in characters as well as in bytes: 8000 ASCII characters, awkward in the same ways as
/// `awkward_instructions` but with no multi-byte character, so that a cut at 7999 characters changes it (the other has 7997 characters).
fn longest_ascii_instructions() -> String {
    let head = "\n  longest: spaces at both ends  \n\n\t- a tabbed line that starts with a dash\n\"quoted\" 'single' %PATH% $HOME\n";
    let tail = "last line \n";
    let mut fill = "a long line of text, ".repeat(400);
    fill.truncate(8000 - head.len() - tail.len());
    let text = format!("{head}{fill}{tail}");
    assert!(text.is_ascii() && text.len() == 8000 && text.chars().count() == 8000);
    text
}

/// Every kind of character an instruction may hold, so that a text changed on its way (an escape, a dropped character, a stripped mark)
/// is seen: it starts with a byte order mark and ends with a backslash, and has backslashes, quotes, shell and cmd characters,
/// variable-looking words, emoji (one joined by a zero-width joiner), a no-break space, a zero-width space, a tab, new lines, lone dashes
/// and non-Latin text.
fn every_character_instructions() -> String {
    let long_run = "x".repeat(200);
    let rules = format!("{}\n{}", "=".repeat(60), "-".repeat(60));
    let parts = [
        "\u{feff}first line after a byte order mark",
        "C:\\Users\\x\\file.txt \\n \\\" \\\\",
        "\"double\" 'single' `tick`",
        "& | < > ^ ! % $ ( ) ; { } [ ] * ? ~ #",
        "%PATH% $HOME ${x} $(y) %%",
        "\u{1F600} \u{1F9D1}\u{200D}\u{1F4BB}",
        "a\u{a0}b c\u{200b}d",
        "three blank lines follow\n\n\nthis line comes after them",
        "line separator\u{2028}then paragraph separator\u{2029}end",
        "decomposed accents e\u{301} a\u{308}",
        "bidi \u{200e}\u{200f}\u{202a}\u{202b}\u{202c}\u{202d}\u{202e}\u{2066}\u{2067}\u{2068}\u{2069} soft\u{ad}hyphen joiner\u{2060} selectors \u{fe0f}\u{e0100} ideographic\u{3000}space \u{2000}\u{2001}\u{2002}\u{2003}\u{2009}\u{200a} spaces    four\n\n\n\nnewlines \u{fffd} private\u{e000}\u{f8ff} tag\u{e0041}\u{e007f} # starts with a hash",
        long_run.as_str(),
        rules.as_str(),
        "# a line that starts with a hash",
        "\u{e9} \u{20ac} \u{4e2d}\u{6587} \u{627}\u{644}\u{639}\u{631}\u{628}\u{64a}\u{629}",
        "-",
        "--",
        "- x",
        "tab\there",
        "ends with a backslash \\",
    ];
    let text = parts.join("\n");
    assert!(text.len() < 8000);
    text
}

fn instructions_in(args: &str) -> Option<String> {
    args.split(" --").find_map(|part| part.strip_prefix("append-system-prompt=")).map(str::to_string)
}

#[test]
fn an_agents_instructions_are_given_to_the_cli_when_its_session_starts_and_when_it_resumes() {
    let mut a = app(false);
    let project = a.work.to_string_lossy().to_string();
    let writer = a.app.create_agent(&project, "writer", "claude", None, "write the tests first").unwrap();
    let plain = a.app.create_agent(&project, "plain", "claude", None, "  \n\t \n  ").unwrap();
    let started = a.app.start_agent(&writer.id).unwrap();
    assert_eq!(instructions_in(&start_args(&a.work, 1)).as_deref(), Some("write the tests first"), "a start gives the CLI the agent's instructions");
    // an agent with nothing written, and a session that is no agent, are given none
    a.app.start_agent(&plain.id).unwrap();
    assert_eq!(instructions_in(&start_args(&a.work, 2)), None, "blank instructions are not given");
    a.app.start(&project).unwrap();
    assert_eq!(instructions_in(&start_args(&a.work, 3)), None, "a session that is no agent has none");
    // the owner edits the agent, the app is opened again, and the session resumes: it is given what is written now
    a.app.update_agent(&writer.id, "writer", "claude", None, "review before you write").unwrap();
    let pid = pid_in(&a.say(&started.session_id, "pid"), "pid=");
    a.app.shutdown();
    wait_gone(pid);
    a.app.reopen(|| open_in(a.dir.path(), false).unwrap());
    a.app.resume(&started.session_id).unwrap();
    // the probe (start 4) asks only whether the conversation exists and is given none; the start that continues it (start 5) is
    assert_eq!(instructions_in(&start_args(&a.work, 4)), None, "the probe is given no instructions");
    let resumed = start_args(&a.work, 5);
    assert!(resumed.contains("--resume"), "{resumed}");
    assert_eq!(instructions_in(&resumed).as_deref(), Some("review before you write"), "a resume gives the CLI what is written now: {resumed}");
    assert!(resumed.contains("--system-prompt-snapshot off"), "an agent with no model is told not to reuse the recorded prompt on a resume too: {resumed}");
}

#[test]
fn an_agents_instructions_reach_the_cli_whole_and_as_one_argument_however_they_are_written() {
    let mut a = app(false);
    let project = a.work.to_string_lossy().to_string();
    let given = |argv: &[String]| argv.iter().filter(|x| x.starts_with("--append-system-prompt")).cloned().collect::<Vec<_>>();
    let first = longest_ascii_instructions();
    let writer = a.app.create_agent(&project, "writer", "claude", None, &first).unwrap();
    let started = a.app.start_agent(&writer.id).unwrap();
    assert_eq!(given(&argv_of(&a.work, 1)), vec![format!("--append-system-prompt={first}")], "a start gives the CLI the whole text as one argument");
    // the owner edits it, the app is opened again, and the session resumes: the start that continues the conversation (start 3, the
    // probe being 2) is given the whole of the new text, as one argument
    let second = every_character_instructions();
    a.app.update_agent(&writer.id, "writer", "claude", None, &second).unwrap();
    let pid = pid_in(&a.say(&started.session_id, "pid"), "pid=");
    a.app.shutdown();
    wait_gone(pid);
    a.app.reopen(|| open_in(a.dir.path(), false).unwrap());
    a.app.resume(&started.session_id).unwrap();
    let resumed = argv_of(&a.work, 3);
    assert!(resumed.iter().any(|x| x == "--resume"), "{resumed:?}");
    assert_eq!(given(&resumed), vec![format!("--append-system-prompt={second}")], "a resume gives the CLI the whole of what is written now");
    let at = resumed.iter().position(|x| x == "--resume").unwrap();
    assert!(!resumed[at + 1].starts_with("--"), "the session id stays next to --resume: {resumed:?}");
}

#[test]
fn a_resumed_agents_session_is_told_not_to_reuse_the_recorded_prompt_also_when_its_instructions_were_cleared() {
    let mut a = app(false);
    let project = a.work.to_string_lossy().to_string();
    let writer = a.app.create_agent(&project, "writer", "claude", Some("haiku"), "never touch the tests").unwrap();
    let started = a.app.start_agent(&writer.id).unwrap();
    let snapshot_off = |argv: &[String]| argv.windows(2).any(|w| w[0] == "--system-prompt-snapshot" && w[1] == "off");
    let first = argv_of(&a.work, 1);
    assert!(!snapshot_off(&first), "a new conversation records the prompt it is given: {first:?}");
    // a session that is no agent's is started too (start 2), and given a turn so that it has a history to resume
    let plain = a.app.start(&project).unwrap().session_id;
    let plain_pid = pid_in(&a.say(&plain, "pid"), "pid=");
    // the owner clears the instructions, the app is opened again, and the sessions resume: the agent's (starts 3 and 4, 3 asking whether
    // the conversation exists) and the plain one (starts 5 and 6)
    a.app.update_agent(&writer.id, "writer", "claude", Some("haiku"), "").unwrap();
    let pid = pid_in(&a.say(&started.session_id, "pid"), "pid=");
    a.app.shutdown();
    wait_gone(pid);
    wait_gone(plain_pid);
    a.app.reopen(|| open_in(a.dir.path(), false).unwrap());
    a.app.resume(&started.session_id).unwrap();
    let probe = argv_of(&a.work, 3);
    assert!(!snapshot_off(&probe), "the question whether the conversation exists is not the resume of the session: {probe:?}");
    let resumed = argv_of(&a.work, 4);
    assert!(resumed.iter().any(|x| x == "--resume"), "{resumed:?}");
    assert!(snapshot_off(&resumed), "the resume is told not to reuse the recorded prompt, so that clearing them reaches the conversation: {resumed:?}");
    let at = resumed.iter().position(|x| x == "--resume").unwrap();
    assert!(!resumed[at + 1].starts_with("--"), "the flag is not put between --resume and the session id: {resumed:?}");
    assert!(!resumed.iter().any(|x| x.starts_with("--append-system-prompt")), "nothing is written any more: {resumed:?}");
    a.app.resume(&plain).unwrap();
    let plain_resumed = argv_of(&a.work, 6);
    assert!(plain_resumed.iter().any(|x| x == "--resume"), "{plain_resumed:?}");
    assert!(!snapshot_off(&plain_resumed), "a session that is no agent's is resumed as it was: {plain_resumed:?}");
}

#[test]
fn an_agent_with_a_model_and_instructions_is_given_both_and_told_to_reread_the_text_on_a_resume() {
    // under the approvals mode the app ships (it asks the host) as well as the one that refuses, and with the owner's settings as well as isolated ones
    for approvals in [Approvals::Refuse, Approvals::AskHost] {
        for settings in [Settings::Owner, Settings::Isolated] {
            model_and_instructions_on_a_start_and_a_resume(ClaudeOptions { program: fake_claude(), approvals, settings, ..ClaudeOptions::default() });
        }
    }
}

fn model_and_instructions_on_a_start_and_a_resume(options: ClaudeOptions) {
    let dir = Dir::new();
    let work = dir.path().join("work");
    std::fs::create_dir(&work).unwrap();
    let mut a = App { app: Slot(Some(AppSupervisor::open(dir.path(), options.clone(), Arc::new(Gate::new(dir.path()))).unwrap())), work, dir };
    let project = a.work.to_string_lossy().to_string();
    let writer = a.app.create_agent(&project, "writer", "claude", Some("haiku"), "first words").unwrap();
    let started = a.app.start_agent(&writer.id).unwrap();
    let snapshot_off = |argv: &[String]| argv.windows(2).any(|w| w[0] == "--system-prompt-snapshot" && w[1] == "off");
    let given = |argv: &[String]| argv.iter().filter(|x| x.starts_with("--append-system-prompt")).cloned().collect::<Vec<_>>();
    let model = |argv: &[String]| argv.windows(2).find(|w| w[0] == "--model").map(|w| w[1].clone());
    let first = argv_of(&a.work, 1);
    assert_eq!((given(&first), model(&first), snapshot_off(&first)), (vec!["--append-system-prompt=first words".to_string()], Some("haiku".to_string()), false), "a new conversation records what it is given: {first:?} under {options:?}");
    // the owner edits the text and keeps the model, the app is opened again, and the session resumes (start 2 asks whether the conversation exists)
    a.app.update_agent(&writer.id, "writer", "claude", Some("haiku"), "second words").unwrap();
    let pid = pid_in(&a.say(&started.session_id, "pid"), "pid=");
    a.app.shutdown();
    wait_gone(pid);
    a.app.reopen(|| AppSupervisor::open(a.dir.path(), options.clone(), Arc::new(Gate::new(a.dir.path()))).unwrap());
    a.app.resume(&started.session_id).unwrap();
    let probe = argv_of(&a.work, 2);
    assert!(!snapshot_off(&probe), "the question whether the conversation exists is not the resume: {probe:?}");
    let resumed = argv_of(&a.work, 3);
    assert!(resumed.iter().any(|x| x == "--resume"), "{resumed:?} under {options:?}");
    assert_eq!((given(&resumed), model(&resumed), snapshot_off(&resumed)), (vec!["--append-system-prompt=second words".to_string()], Some("haiku".to_string()), true), "a resume of an agent that has instructions is told not to reuse the recorded prompt and is given what is written now: {resumed:?} under {options:?}");
}

#[test]
fn a_resume_in_the_app_that_stays_open_is_given_what_is_written_now() {
    let a = app(false);
    let project = a.work.to_string_lossy().to_string();
    let writer = a.app.create_agent(&project, "writer", "claude", None, "first words").unwrap();
    let started = a.app.start_agent(&writer.id).unwrap();
    a.say(&started.session_id, "hi");
    // the owner edits the agent, the CLI ends on its own (the session is suspended, not ended), and the session is resumed in the same app
    a.app.update_agent(&writer.id, "writer", "claude", None, "second words").unwrap();
    let _ = a.app.send(&started.session_id, "exit-clean");
    wait_until("the session to be no longer live", LIMIT, || a.app.list().unwrap().iter().any(|s| s.session_id == started.session_id && s.state != SessionState::Idle && s.state != SessionState::Running));
    a.app.resume(&started.session_id).unwrap();
    // start 1 began the session, start 2 asked whether the conversation exists, start 3 continues it
    let resumed = argv_of(&a.work, 3);
    assert!(resumed.iter().any(|x| x == "--resume"), "{resumed:?}");
    let given: Vec<String> = resumed.iter().filter(|x| x.starts_with("--append-system-prompt")).cloned().collect();
    assert_eq!(given, vec!["--append-system-prompt=second words".to_string()], "a resume is given what is written now, not what the session was started with: {resumed:?}");
}

#[test]
fn resume_keeps_or_refuses_when_agent_profile_cannot_be_read() {
    let dir = Dir::new();
    let work = dir.path().join("work");
    std::fs::create_dir(&work).unwrap();
    let gate = Arc::new(Gate::new(dir.path()));
    let app = AppSupervisor::open(dir.path(), ClaudeOptions { program: fake_claude(), approvals: Approvals::Refuse, ..ClaudeOptions::default() }, gate.clone()).unwrap();
    let project = work.to_string_lossy().to_string();
    let agent = app.create_agent_with_profile(&project, "builder", "claude", None, "builds", Some("builder")).unwrap();
    let session = app.start_agent(&agent.id).unwrap().session_id;
    let request = ApprovalRequest::named(session.clone(), project, "profile-check", "Edit");
    assert_eq!(gate.verdict(&request).decision, Decision::Allow, "the agent's Builder profile is bound at start");

    app.send(&session, "exit-clean").unwrap();
    wait_until("the agent session to suspend", LIMIT, || app.list().unwrap().iter().any(|item| item.session_id == session && item.state == SessionState::Suspended));
    let starts_before = std::fs::read_to_string(work.join(".fake-claude").join("starts.log")).unwrap().lines().count();
    // The store is still open, but its profile column becomes unreadable before the next resume.
    let db = rusqlite::Connection::open(dir.path().join("agents").join("agents.db")).unwrap();
    db.execute_batch("ALTER TABLE agents RENAME COLUMN profile TO profile_gone").unwrap();

    let refused = app.resume(&session).unwrap_err();
    assert_eq!(refused.code, "agents_unavailable");
    assert_eq!(gate.verdict(&request).decision, Decision::Allow, "a failed read must not clear the Builder binding");
    assert_eq!(app.list().unwrap().iter().find(|item| item.session_id == session).unwrap().state, SessionState::Suspended);
    assert_eq!(std::fs::read_to_string(work.join(".fake-claude").join("starts.log")).unwrap().lines().count(), starts_before, "a failed read must not start the CLI");
}

#[test]
fn an_edit_made_while_the_app_stays_open_reaches_the_next_start_of_the_agent() {
    let a = app(false);
    let project = a.work.to_string_lossy().to_string();
    let lead = a.app.create_agent(&project, "lead", "claude", None, "plans the work").unwrap();
    let writer = a.app.create_agent(&project, "writer", "claude", None, "first words").unwrap();
    // the writer answers to the lead: an agent that answers to another, and the one others answer to, are given their instructions too
    a.app.set_agent_orchestrator(&writer.id, Some(&lead.id)).unwrap();
    // The stand-in writes its line when its process starts, so two starts made back to back may be written down in either order,
    // and this test reads the lines by their place: each start is waited for before the next is made.
    a.app.start_agent(&writer.id).unwrap();
    argv_of(&a.work, 1);
    a.app.update_agent(&writer.id, "writer", "claude", None, "second words").unwrap();
    a.app.start_agent(&writer.id).unwrap();
    argv_of(&a.work, 2);
    a.app.start_agent(&lead.id).unwrap();
    argv_of(&a.work, 3);
    let given = |nth: usize| argv_of(&a.work, nth).into_iter().filter(|x| x.starts_with("--append-system-prompt")).collect::<Vec<_>>();
    assert_eq!(given(1), vec!["--append-system-prompt=first words".to_string()], "an agent that answers to another is given its instructions");
    assert_eq!(given(2), vec!["--append-system-prompt=second words".to_string()], "the reader is not kept from the first read");
    assert_eq!(given(3), vec!["--append-system-prompt=plans the work".to_string()], "the agent that others answer to is given its instructions");
    // an agent with nothing written is given nothing, though it answers to an agent that has text
    let quiet = a.app.create_agent(&project, "quiet", "claude", None, "").unwrap();
    a.app.set_agent_orchestrator(&quiet.id, Some(&lead.id)).unwrap();
    a.app.start_agent(&quiet.id).unwrap();
    assert_eq!(given(4), Vec::<String>::new(), "an agent with nothing written is not given its orchestrator's instructions");
}

#[test]
fn an_agent_whose_instructions_cannot_be_read_is_not_started_or_resumed_without_them() {
    let mut a = app(false);
    let project = a.work.to_string_lossy().to_string();
    let writer = a.app.create_agent(&project, "writer", "claude", Some("haiku"), "never touch the tests").unwrap();
    let started = a.app.start_agent(&writer.id).unwrap();
    assert_eq!(instructions_in(&start_args(&a.work, 1)).as_deref(), Some("never touch the tests"));
    let pid = pid_in(&a.say(&started.session_id, "pid"), "pid=");
    a.app.shutdown();
    wait_gone(pid);
    a.app.reopen(|| open_in(a.dir.path(), false).unwrap());
    // the agents file stops answering the one question a start asks it
    {
        let c = rusqlite::Connection::open(a.dir.path().join("agents").join("agents.db")).unwrap();
        c.execute_batch("ALTER TABLE agents RENAME COLUMN role TO role_gone").unwrap();
    }
    let outcome = a.app.resume(&started.session_id);
    let said = match &outcome {
        Ok(events) => format!("{events:?}"),
        Err(e) => e.message.clone(),
    };
    assert!(said.contains("instructions of this agent could not be read") && said.contains("no such column"), "the owner is told why, with the store's own words: {said}");
    // and the CLI was not started on it, with a probe or without: no second start was written down
    std::thread::sleep(Duration::from_millis(500));
    let starts = std::fs::read_to_string(a.work.join(".fake-claude").join("starts.log")).unwrap_or_default();
    assert_eq!(starts.lines().count(), 1, "the CLI was started again without the instructions: {starts}");
}

#[test]
fn an_agents_session_is_not_resumed_without_its_instructions_when_the_agents_file_cannot_be_opened() {
    let mut a = app(false);
    let project = a.work.to_string_lossy().to_string();
    let writer = a.app.create_agent(&project, "writer", "claude", Some("haiku"), "never touch the tests").unwrap();
    let started = a.app.start_agent(&writer.id).unwrap();
    let pid = pid_in(&a.say(&started.session_id, "pid"), "pid=");
    a.app.shutdown();
    wait_gone(pid);
    // let go of the agents file, damage it so that it is no database, and open the app on it again
    let elsewhere = Dir::new();
    a.app.reopen(|| open_in(elsewhere.path(), false).unwrap());
    std::fs::write(a.dir.path().join("agents").join("agents.db"), vec![b'x'; 4096]).unwrap();
    a.app.reopen(|| open_in(a.dir.path(), false).unwrap());
    assert_eq!(a.app.list_agents(&project).unwrap_err().code, "agents_unavailable", "the damaged file is not readable");
    let said = match a.app.resume(&started.session_id) {
        Ok(events) => format!("{events:?}"),
        Err(e) => e.message,
    };
    assert!(said.contains("instructions of this agent could not be read") && said.contains("agents_unavailable") && said.contains("file is not a database"), "the owner is told what could not be read and why: {said}");
    std::thread::sleep(Duration::from_millis(500));
    let starts = std::fs::read_to_string(a.work.join(".fake-claude").join("starts.log")).unwrap_or_default();
    assert_eq!(starts.lines().count(), 1, "the CLI was started again without the instructions: {starts}");
    // a session that is no agent's does not need the agents file, and starts
    a.app.start(&project).unwrap();
    assert_eq!(instructions_in(&start_args(&a.work, 2)), None);
}

#[test]
fn a_session_of_an_agent_that_was_removed_resumes_with_no_instructions() {
    let mut a = app(false);
    let project = a.work.to_string_lossy().to_string();
    let writer = a.app.create_agent(&project, "writer", "claude", None, "never touch the tests").unwrap();
    let started = a.app.start_agent(&writer.id).unwrap();
    let pid = pid_in(&a.say(&started.session_id, "pid"), "pid=");
    a.app.shutdown();
    wait_gone(pid);
    a.app.reopen(|| open_in(a.dir.path(), false).unwrap());
    a.app.remove_agent(&writer.id).unwrap();
    a.app.resume(&started.session_id).unwrap();
    // the probe is start 2 and the start that continues the conversation start 3: the agent is gone, so its text is too
    let resumed = start_args(&a.work, 3);
    assert!(resumed.contains("--resume"), "{resumed}");
    assert_eq!(instructions_in(&resumed), None, "a removed agent's session is not given its old instructions: {resumed}");
}

#[test]
fn a_session_started_as_an_agent_runs_on_that_agents_backend_and_model_and_an_unusable_provider_is_refused() {
    let a = app_limited(2);
    let project = a.work.to_string_lossy().to_string();
    let writer = a.app.create_agent(&project, "writer", "claude", Some("Claude-Opus-5-5[1m]/x:y"), "writes the code").unwrap();
    let plain = a.app.create_agent(&project, "plain", "claude", None, "").unwrap();
    let codex = a.app.create_agent(&project, "reviewer", "codex", Some("gpt-5"), "").unwrap();
    assert_eq!(a.app.list_agents(&project).unwrap().iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), vec!["writer", "plain", "reviewer"]);

    // the agent's session: its folder, its backend, its model, and its id in the log and in the list
    let started = a.app.start_agent(&writer.id).unwrap();
    assert_eq!(started.cwd, dream_command_lib::app_supervisor::canonical_folder(&project).unwrap());
    assert_eq!(started.events[0].kind, EventKind::SessionStarted { backend: "claude".into(), cwd: started.cwd.clone(), agent_id: Some(writer.id.clone()), model: Some("Claude-Opus-5-5[1m]/x:y".into()) });
    let listed = a.app.list().unwrap().into_iter().find(|s| s.session_id == started.session_id).unwrap();
    assert_eq!((listed.agent_id.as_deref(), listed.model.as_deref()), (Some(writer.id.as_str()), Some("Claude-Opus-5-5[1m]/x:y")));
    assert_eq!(model_in(&start_args(&a.work, 1)).as_deref(), Some("Claude-Opus-5-5[1m]/x:y"), "the CLI was started on the agent's model");

    // an agent with no model: the CLI is given none; a plain start of a session is no agent
    let second = a.app.start_agent(&plain.id).unwrap();
    assert_eq!(model_in(&start_args(&a.work, 2)), None);
    assert_eq!(a.app.list().unwrap().into_iter().find(|s| s.session_id == second.session_id).unwrap().agent_id.as_deref(), Some(plain.id.as_str()));
    // the limit counts an agent's session like any other, and the refusal starts nothing
    let before = a.app.list().unwrap().len();
    assert_eq!(a.app.start_agent(&writer.id).unwrap_err().code, "too_many_sessions");
    assert_eq!(a.app.list().unwrap().len(), before);

    // the longest name a model may be, with every kind of mark in it, is the agent's model as it is: in the file, at the start, in the list and in the log
    a.app.end(&second.session_id).unwrap();
    let longest = format!("{}abcdefgh", "a.b_c:d[1m]/".repeat(10));
    let long = a.app.create_agent(&project, "long", "claude", Some(&longest), "").unwrap();
    assert_eq!(long.model.as_deref(), Some(longest.as_str()), "as made");
    assert_eq!(a.app.list_agents(&project).unwrap().iter().find(|x| x.id == long.id).unwrap().model.as_deref(), Some(longest.as_str()), "as listed");
    let third = a.app.start_agent(&long.id).unwrap();
    assert!(matches!(&third.events[0].kind, EventKind::SessionStarted { model: Some(m), .. } if *m == longest), "in the log");
    assert_eq!(model_in(&start_args(&a.work, 3)).as_deref(), Some(longest.as_str()), "on the command line");
    assert_eq!(a.app.list().unwrap().into_iter().find(|s| s.session_id == third.session_id).unwrap().model.as_deref(), Some(longest.as_str()), "in the session list");
    a.app.end(&third.session_id).unwrap();
    let before = a.app.list().unwrap().len();

    // a provider the app cannot start is refused, with the one it can, and nothing was started for it
    let refused = a.app.start_agent(&codex.id).unwrap_err();
    assert_eq!(refused.code, "provider_unavailable");
    assert!(refused.message.contains("codex") && refused.message.contains("claude") && refused.message.contains("grok"), "{}", refused.message);
    assert_eq!(a.app.list().unwrap().len(), before, "no session was made for the refused agent");
    // no such agent
    assert_eq!(a.app.start_agent("nobody").unwrap_err().code, "unknown_agent");
    // a backend whose name only begins like a registered one is another backend
    let lookalike = a.app.create_agent(&project, "lookalike", "claude-extra", None, "").unwrap();
    assert_eq!(a.app.start_agent(&lookalike.id).unwrap_err().code, "provider_unavailable");
    // ... and one that is only the beginning of a registered name is another backend too
    for short in ["c", "clau"] {
        let agent = a.app.create_agent(&project, &format!("short-{short}"), short, None, "").unwrap();
        assert_eq!(a.app.start_agent(&agent.id).unwrap_err().code, "provider_unavailable", "{short}");
    }
    // the agents of a folder are found by the folder however it is written
    let roundabout = format!("{}/../{}", project, a.work.file_name().unwrap().to_string_lossy());
    assert_eq!(a.app.list_agents(&roundabout).unwrap().len(), a.app.list_agents(&project).unwrap().len());
    assert!(a.app.list_agents(&roundabout).unwrap().len() >= 4);
}

#[test]
fn routes_command_to_registered_backend_and_project_agent_without_fallback() {
    let a = app(false);
    let project = a.work.to_string_lossy().to_string();
    let writer = a.app.create_agent(&project, "writer", "claude", Some("test-model"), "writes").unwrap();
    let unavailable = a.app.create_agent(&project, "reviewer", "codex", None, "reviews").unwrap();
    let routed = a.app.dispatch_command(&project, "Hello", Some("claude"), Some(&writer.id)).unwrap();
    assert_eq!(routed.backend, "claude");
    assert_eq!(routed.agent_id.as_deref(), Some(writer.id.as_str()));
    assert!(matches!(&routed.events[0].kind, EventKind::SessionStarted { agent_id: Some(id), model: Some(model), .. } if id == &writer.id && model == "test-model"));
    let before = a.app.list().unwrap().len();
    assert_eq!(a.app.dispatch_command(&project, "Hello", None, Some(&unavailable.id)).unwrap_err().code, "provider_unavailable");
    assert_eq!(a.app.dispatch_command(&project, "Hello", Some("codex"), None).unwrap_err().code, "provider_unavailable");
    assert_eq!(a.app.dispatch_command(&project, "Hello", Some("codex"), Some(&writer.id)).unwrap_err().code, "provider_conflict");
    assert_eq!(a.app.list().unwrap().len(), before, "a refused route starts no other provider");
}

#[test]
fn dispatches_routed_command_through_the_existing_owner_message_path() {
    let a = app(false);
    let project = a.work.to_string_lossy().to_string();
    assert_eq!(a.app.dispatch_command(&project, "  ", None, None).unwrap_err().code, "empty_command");
    assert!(a.app.list().unwrap().is_empty());
    // Antigravity, Claude, and Grok are registered, so a command with no provider has to name one.
    let choose = a.app.dispatch_command(&project, "Review this", None, None).unwrap_err();
    assert_eq!(choose.code, "provider_required");
    assert!(choose.message.contains("antigravity") && choose.message.contains("claude") && choose.message.contains("grok"), "{}", choose.message);
    let dispatched = a.app.dispatch_command(&project, "  Review this  ", Some("claude"), None).unwrap();
    assert_eq!(dispatched.backend, "claude");
    assert!(dispatched.events.iter().any(|event| matches!(&event.kind, EventKind::MessageSent { from, text } if from == "owner" && text == "  Review this  ")));
    let log = a.wait_log(&dispatched.session_id, "the dispatched turn to end", |events| events.iter().any(|event| matches!(event.kind, EventKind::TurnEnded { .. })));
    assert!(log.iter().any(|event| matches!(&event.kind, EventKind::MessageSent { from, .. } if from == "owner")));
}

#[test]
fn an_agents_folder_that_is_gone_is_refused_and_the_agents_are_there_after_the_app_is_opened_again() {
    let dir = Dir::new();
    let project = dir.path().join("project");
    std::fs::create_dir(&project).unwrap();
    let id = {
        let app = open_in(dir.path(), false).unwrap();
        let agent = app.create_agent(&project.to_string_lossy(), "writer", "claude", None, "").unwrap();
        app.shutdown();
        agent.id
    };
    let app = open_in(dir.path(), false).unwrap();
    assert_eq!(app.list_agents(&project.to_string_lossy()).unwrap().len(), 1, "the agent was kept in agents.db");
    std::fs::remove_dir_all(&project).unwrap();
    assert_eq!(app.start_agent(&id).unwrap_err().code, "bad_folder");
    assert_eq!(app.list().unwrap().len(), 0);
    // an agent cannot be made for a folder that does not exist
    assert_eq!(app.create_agent(&project.to_string_lossy(), "x", "claude", None, "").unwrap_err().code, "bad_folder");
}

#[test]
fn an_agents_model_that_someone_edited_in_the_file_into_something_that_is_not_a_name_is_refused_at_the_start_and_starts_nothing() {
    let a = app(false);
    let project = a.work.to_string_lossy().to_string();
    let agent = a.app.create_agent(&project, "edited", "claude", Some("Claude-Opus-5-5[1m]/x:y"), "").unwrap();
    let before = a.app.list().unwrap().len();
    for bad in ["--dangerously-skip-permissions", "two words", "a&b", "a\"b", "a\nb", "", "-x", &"m".repeat(129)] {
        {
            let c = rusqlite::Connection::open(a.dir.path().join("agents").join("agents.db")).unwrap();
            c.execute("UPDATE agents SET model = ?1 WHERE id = ?2", rusqlite::params![bad, agent.id]).unwrap();
        }
        assert_eq!(a.app.start_agent(&agent.id).unwrap_err().code, "malformed_request", "{bad:?} is not a name");
        assert_eq!(a.app.list().unwrap().len(), before, "no session was made for {bad:?}");
    }
    assert!(!a.work.join(".fake-claude").join("starts.log").exists(), "the stand-in claude was never started");
    // the name that was there before is a name: put it back and the agent starts on it
    {
        let c = rusqlite::Connection::open(a.dir.path().join("agents").join("agents.db")).unwrap();
        c.execute("UPDATE agents SET model = 'Claude-Opus-5-5[1m]/x:y' WHERE id = ?1", rusqlite::params![agent.id]).unwrap();
    }
    a.app.start_agent(&agent.id).unwrap();
    assert_eq!(model_in(&start_args(&a.work, 1)).as_deref(), Some("Claude-Opus-5-5[1m]/x:y"));
}

#[test]
fn an_agents_file_that_cannot_be_used_does_not_stop_the_sessions_and_each_agent_call_says_why() {
    let dir = Dir::new();
    let folder = dir.path().join("agents");
    std::fs::create_dir(&folder).unwrap();
    {
        let c = rusqlite::Connection::open(folder.join("agents.db")).unwrap();
        c.execute_batch("CREATE TABLE notes (t TEXT)").unwrap();
    }
    let work = dir.path().join("work");
    std::fs::create_dir(&work).unwrap();
    let app = open_in(dir.path(), false).expect("the app opens without its agents");
    assert!(app.start(&work.to_string_lossy()).is_ok(), "a session without an agent still starts");
    for result in [app.list_agents(&work.to_string_lossy()).map(|_| ()), app.create_agent(&work.to_string_lossy(), "a", "claude", None, "").map(|_| ()), app.start_agent("x").map(|_| ())] {
        assert_eq!(result.unwrap_err().code, "agents_unavailable");
    }
}

#[test]
fn the_agent_commands_are_the_fields_of_an_agent_and_an_id_and_each_is_registered() {
    // The window reaches the agents only through these: no command takes supervisor text, and one that is not registered in lib.rs is no command.
    let commands = code_of("src/commands/agents.rs");
    let handlers: Vec<&str> = commands.lines().filter_map(|l| l.trim().strip_prefix("pub async fn ")).filter_map(|l| l.split('(').next()).filter(|n| n.starts_with("agent_")).collect();
    assert_eq!(handlers, ["agent_list", "agent_backends", "agent_create", "agent_update", "agent_models", "agent_signed_in", "agent_set_orchestrator", "agent_remove", "agent_start"]);
    // registered in the handler list itself: the `use` line of lib.rs names them too, so it is the list that is read
    let lib = code_of("src/lib.rs");
    let list = &lib[lib.find("generate_handler![").expect("lib.rs has a handler list")..];
    let list = &list[..list.find(']').unwrap()];
    for name in &handlers {
        assert!(list.contains(&format!("{name},")), "{name} is not in the handler list of lib.rs");
    }
    // each command is one call to the function that does the work, with what it was given and nothing else
    for (name, call) in [
        ("agent_list", "list_in(&state, project).await"),
        ("agent_backends", "backends_in(&state).await"),
        ("agent_create", "create_in(&state, project, name, backend, model, role, profile, tool_rules).await"),
        ("agent_update", "update_in(&state, id, name, backend, model, role, profile, tool_rules).await"),
        ("agent_models", "models_in(&state, backend).await"),
        ("agent_signed_in", "signed_in_in(&state, backend).await"),
        ("agent_set_orchestrator", "set_orchestrator_in(&state, id, orchestrator).await"),
        ("agent_remove", "remove_in(&state, id).await"),
        ("agent_start", "start_in(&state, id).await"),
    ] {
        let at = commands.find(&format!("pub async fn {name}(")).unwrap();
        let body = &commands[at..];
        let body = &body[body.find('{').unwrap()..body.find("\n}").unwrap()];
        assert_eq!(body.trim_matches(|c: char| c == '{' || c.is_whitespace()), call, "{name} must be that one call");
    }
}

#[test]
fn a_backend_other_than_grok_is_not_asked_whether_it_is_signed_in() {
    let dir = Dir::new();
    let app = open_in(dir.path(), false).unwrap();
    assert_eq!(app.agent_signed_in("claude"), None);
    assert_eq!(app.agent_signed_in("codex"), None);
}

fn block_on<T>(work: impl std::future::Future<Output = T>) -> T {
    tauri::async_runtime::block_on(work)
}

fn state_of(mut a: App) -> (SessionsState, App) {
    a.app.close(); // the app that `app` opened is dropped, and lets go of the log, before this one opens it
    let state = SessionsState::new();
    state.install(Ok(Arc::new(open_in(a.dir.path(), false).unwrap())));
    (state, a)
}

#[test]
fn the_agent_commands_do_the_work_with_what_the_window_sends_and_hand_back_what_the_store_holds() {
    use dream_command_lib::commands::agents::{backends_in, create_in, list_in, models_in, remove_in, set_orchestrator_in, start_in, update_in};
    let (state, a) = state_of(app(false));
    drop(a.app);
    let project = a.work.to_string_lossy().to_string();

    assert_eq!(block_on(backends_in(&state)).unwrap(), vec!["antigravity".to_string(), "claude".to_string(), "grok".to_string()]);
    assert!(block_on(models_in(&state, "claude".into())).unwrap().is_empty());
    // every field goes to its own place: the model and the role are not dropped or swapped
    let lead = block_on(create_in(&state, project.clone(), "lead".into(), "claude".into(), Some("claude-opus-5-5".into()), "plans the work".into(), None, None)).unwrap();
    assert_eq!((lead.name.as_str(), lead.backend.as_str(), lead.model.as_deref(), lead.role.as_str(), lead.profile.as_deref()), ("lead", "claude", Some("claude-opus-5-5"), "plans the work", None));
    let worker = block_on(create_in(&state, project.clone(), "worker".into(), "claude".into(), None, "builds".into(), None, None)).unwrap();
    assert_eq!(worker.model, None);
    let listed = block_on(list_in(&state, project.clone())).unwrap();
    assert_eq!(listed.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), vec!["lead", "worker"]);
    assert!(block_on(list_in(&state, a.dir.path().to_string_lossy().to_string())).unwrap().is_empty(), "the list is the project asked for");

    // the instructions arrive as written through the window's commands too: the longest text, over several lines, blanks at both ends
    let ascii = longest_ascii_instructions();
    let long = block_on(create_in(&state, project.clone(), "long".into(), "claude".into(), None, ascii.clone(), None, None)).unwrap();
    assert_eq!(long.role, ascii, "what create gives back");
    assert_eq!(block_on(list_in(&state, project.clone())).unwrap().iter().find(|x| x.id == long.id).unwrap().role, ascii, "what the list holds");
    let long = block_on(update_in(&state, long.id.clone(), "long".into(), "claude".into(), None, awkward_instructions("edited"), None, None)).unwrap();
    assert_eq!(long.role, awkward_instructions("edited"), "what update gives back");
    assert_eq!(block_on(list_in(&state, project.clone())).unwrap().iter().find(|x| x.id == long.id).unwrap().role, awkward_instructions("edited"), "what the list holds after an edit");
    let long = block_on(update_in(&state, long.id.clone(), "long".into(), "claude".into(), None, ascii.clone(), None, None)).unwrap();
    assert_eq!(long.role, ascii, "what update gives back for the text with no multi-byte character");
    let every = every_character_instructions();
    let long = block_on(update_in(&state, long.id.clone(), "long".into(), "claude".into(), None, every.clone(), None, None)).unwrap();
    assert_eq!(long.role, every, "what update gives back for a text with every kind of character");
    assert_eq!(block_on(list_in(&state, project.clone())).unwrap().iter().find(|x| x.id == long.id).unwrap().role, every, "what the list holds");
    let made = block_on(create_in(&state, project.clone(), "made".into(), "claude".into(), None, every.clone(), None, None)).unwrap();
    assert_eq!(made.role, every, "what create gives back for a text with every kind of character");
    block_on(remove_in(&state, made.id.clone())).unwrap();
    block_on(remove_in(&state, long.id.clone())).unwrap();
    // an edit changes the agent named, with every field, and the backend is the one sent (a codex agent stays codex)
    let edited = block_on(update_in(&state, worker.id.clone(), "builder".into(), "claude".into(), Some("claude-sonnet-5-5[1m]".into()), "builds it".into(), Some("reviewer".into()), None)).unwrap();
    assert_eq!((edited.id.as_str(), edited.name.as_str(), edited.model.as_deref(), edited.role.as_str(), edited.profile.as_deref()), (worker.id.as_str(), "builder", Some("claude-sonnet-5-5[1m]"), "builds it", Some("reviewer")));
    let codex = block_on(create_in(&state, project.clone(), "reviewer".into(), "codex".into(), Some("gpt-5".into()), "".into(), Some("builder".into()), None)).unwrap();
    assert_eq!(codex.profile.as_deref(), Some("builder"));
    let kept = block_on(update_in(&state, codex.id.clone(), "reviewer".into(), "codex".into(), Some("gpt-5".into()), "reads the diff".into(), Some("custom".into()), None)).unwrap();
    assert_eq!((kept.backend.as_str(), kept.role.as_str(), kept.profile.as_deref()), ("codex", "reads the diff", Some("custom")));
    assert_eq!(block_on(update_in(&state, worker.id.clone(), "lead".into(), "claude".into(), None, "".into(), Some("nope".into()), None)).unwrap_err().code, "bad_request");
    assert_eq!(block_on(list_in(&state, project.clone())).unwrap().iter().find(|x| x.id == worker.id).unwrap().profile.as_deref(), Some("reviewer"), "a refused profile changed nothing");
    assert_eq!(block_on(update_in(&state, worker.id.clone(), "lead".into(), "claude".into(), None, "".into(), None, None)).unwrap_err().code, "name_taken");

    // the orchestrator the window names is the one stored, and None clears it
    assert_eq!(block_on(set_orchestrator_in(&state, worker.id.clone(), Some(lead.id.clone()))).unwrap().orchestrator_id.as_deref(), Some(lead.id.as_str()));
    assert_eq!(block_on(list_in(&state, project.clone())).unwrap().iter().find(|x| x.id == worker.id).unwrap().orchestrator_id.as_deref(), Some(lead.id.as_str()));
    assert_eq!(block_on(remove_in(&state, lead.id.clone())).unwrap_err().code, "orchestrator_refused");
    assert!(block_on(set_orchestrator_in(&state, worker.id.clone(), None)).unwrap().orchestrator_id.is_none());

    // a start is the agent named: its session is in its folder and on its model
    let started = block_on(start_in(&state, lead.id.clone())).unwrap();
    assert_eq!(started.events[0].kind, EventKind::SessionStarted { backend: "claude".into(), cwd: started.cwd.clone(), agent_id: Some(lead.id.clone()), model: Some("claude-opus-5-5".into()) });
    assert_eq!(block_on(start_in(&state, codex.id.clone())).unwrap_err().code, "provider_unavailable");
    assert_eq!(block_on(start_in(&state, "no-such-agent".into())).unwrap_err().code, "unknown_agent");

    // removed is removed
    block_on(remove_in(&state, worker.id.clone())).unwrap();
    assert_eq!(block_on(remove_in(&state, worker.id.clone())).unwrap_err().code, "unknown_agent");
    state.stop();

    // with no supervisor each says why, in the supervisor's words
    let none = SessionsState::new();
    assert_eq!(block_on(backends_in(&none)).unwrap_err().code, "log_unavailable");
    assert_eq!(block_on(list_in(&none, project)).unwrap_err().code, "log_unavailable");
}

#[test]
fn an_antigravity_agent_starts_with_its_model_and_instructions_gates_approvals_and_resumes() {
    use dream_command_lib::supervisor::antigravity::{AntigravityOptions, Approvals as AgyApprovals};
    let dir = Dir::new();
    let work = dir.path().join("work");
    std::fs::create_dir(&work).unwrap();
    let claude_opts = ClaudeOptions { program: fake_claude(), approvals: Approvals::AskHost, ..ClaudeOptions::default() };
    let agy_opts = AntigravityOptions {
        program: support::fake_agy(),
        approvals: AgyApprovals::AskHost,
        state_dir: Some(dir.path().join("sessions").join("antigravity")),
        ..AntigravityOptions::default()
    };
    let open = || AppSupervisor::open_with_backends(dir.path(), claude_opts.clone(), None, Some(agy_opts.clone()), Arc::new(Gate::new(dir.path()))).unwrap();

    let sup = open();
    let project = work.to_string_lossy().to_string();
    let agent = sup.create_agent(&project, "gemini", "antigravity", Some("gemini-4-hydrogen-low"), "answer tersely").unwrap();
    let started = sup.start_agent(&agent.id).unwrap();
    assert_eq!(
        started.events[0].kind,
        EventKind::SessionStarted {
            backend: "antigravity".into(),
            cwd: started.cwd.clone(),
            agent_id: Some(agent.id.clone()),
            model: Some("gemini-4-hydrogen-low".into()),
        }
    );
    let sid = started.session_id;
    let before = count(&sup.replay(&sid, 0).unwrap(), "turn_ended");
    sup.send(&sid, "model").unwrap();
    let mut log = Vec::new();
    wait_until("model reply", LIMIT, || {
        log = sup.replay(&sid, 0).unwrap();
        count(&log, "turn_ended") > before
    });
    assert_eq!(words(&log), "gemini-4-hydrogen-low");

    sup.shutdown();
    drop(sup);
    let sup = open();
    assert_eq!(sup.list().unwrap()[0].state, SessionState::Suspended);
    sup.resume(&sid).unwrap();
    let before = count(&sup.replay(&sid, 0).unwrap(), "turn_ended");
    sup.send(&sid, "say back").unwrap();
    wait_until("resumed reply", LIMIT, || {
        log = sup.replay(&sid, 0).unwrap();
        count(&log, "turn_ended") > before
    });
    assert!(words(&log).contains("back "));
    assert!(!words(&log).contains("REPLAYED_HISTORY_SHOULD_NOT_APPEAR"));
    sup.shutdown();
}

#[test]
fn the_app_offers_the_backends_it_can_start_and_edits_orders_and_removes_agents_under_the_store_s_rules() {
    let a = app(false);
    let project = a.work.to_string_lossy().to_string();
    assert_eq!(a.app.agent_backends(), vec!["antigravity".to_string(), "claude".to_string(), "grok".to_string()], "Antigravity, Claude, and Grok are registered; Codex still waits until it is signed in");

    let lead = a.app.create_agent(&project, "lead", "claude", Some("claude-opus-5-5"), "plans").unwrap();
    let worker = a.app.create_agent(&project, "worker", "claude", None, "").unwrap();

    // an edit changes the four fields and leaves what the agent answers to
    let edited = a.app.update_agent(&worker.id, "builder", "claude", Some("claude-sonnet-5-5[1m]"), "builds it").unwrap();
    assert_eq!((edited.name.as_str(), edited.model.as_deref(), edited.role.as_str()), ("builder", Some("claude-sonnet-5-5[1m]"), "builds it"));
    assert_eq!(a.app.update_agent(&worker.id, "lead", "claude", None, "").unwrap_err().code, "name_taken");
    assert_eq!(a.app.update_agent(&worker.id, "builder", "claude", Some("-rf"), "").unwrap_err().code, "bad_request");
    assert_eq!(a.app.update_agent("no-such-agent", "x", "claude", None, "").unwrap_err().code, "unknown_agent");
    // a refused edit changes nothing
    let listed = a.app.list_agents(&project).unwrap();
    assert_eq!(listed.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), vec!["lead", "builder"]);

    // an orchestrator: set, never to itself, never in a cycle; the one others answer to cannot be removed
    let set = a.app.set_agent_orchestrator(&worker.id, Some(&lead.id)).unwrap();
    assert_eq!(set.orchestrator_id.as_deref(), Some(lead.id.as_str()));
    assert_eq!(a.app.set_agent_orchestrator(&lead.id, Some(&lead.id)).unwrap_err().code, "orchestrator_refused");
    assert_eq!(a.app.set_agent_orchestrator(&lead.id, Some(&worker.id)).unwrap_err().code, "orchestrator_refused");
    assert_eq!(a.app.remove_agent(&lead.id).unwrap_err().code, "orchestrator_refused");
    assert!(a.app.set_agent_orchestrator(&worker.id, None).unwrap().orchestrator_id.is_none());

    // removed, and gone after the app is opened again
    a.app.remove_agent(&worker.id).unwrap();
    assert_eq!(a.app.remove_agent(&worker.id).unwrap_err().code, "unknown_agent");
    assert_eq!(a.app.list_agents(&project).unwrap().iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), vec!["lead"]);
    drop(a.app);
    let again = open_in(a.dir.path(), false).unwrap();
    assert_eq!(again.list_agents(&project).unwrap().iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), vec!["lead"]);
}

#[test]
fn the_delivery_host_of_the_app_fails_a_start_or_a_resume_the_supervisor_refuses_and_gives_the_id_of_a_session_that_works() {
    use dream_command_lib::handoffs::delivery::DeliveryHost;
    let a = app(false);
    let project = a.work.to_string_lossy().to_string();
    let writer = a.app.create_agent(&project, "writer", "claude", None, "").unwrap();
    let host: &dyn DeliveryHost = &*a.app;

    // a start the supervisor refuses is an error in its words, and not an empty session id that a delivery would then talk to
    let refused = host.start("no-such-agent").unwrap_err();
    assert!(!refused.is_empty(), "a refused start says why");
    assert!(a.app.list().unwrap().is_empty(), "the refused start made no session");

    // a start that works gives the id of a session the supervisor lists, as that agent's
    let id = host.start(&writer.id).unwrap();
    assert!(!id.is_empty());
    let listed = a.app.list().unwrap().into_iter().find(|s| s.session_id == id).expect("the id is a session the app lists");
    assert_eq!(listed.agent_id.as_deref(), Some(writer.id.as_str()));

    // a resume of a session that is not there is an error, and not a resume that the delivery then believes
    let resume_error = host.resume("no-such-session").unwrap_err();
    assert!(!resume_error.is_empty(), "resuming a session that does not exist fails, and says why");
}

#[test]
fn the_delivery_host_of_the_app_fails_a_send_to_a_session_that_is_not_there_and_finds_the_newest_live_session_of_an_agent() {
    use dream_command_lib::handoffs::delivery::DeliveryHost;
    let a = app(false);
    let project = a.work.to_string_lossy().to_string();
    let writer = a.app.create_agent(&project, "writer", "claude", None, "").unwrap();
    let other = a.app.create_agent(&project, "other", "claude", None, "").unwrap();
    let host: &dyn DeliveryHost = &*a.app;

    // a send the supervisor refuses is an error, and not a message the delivery then counts as said
    let send_error = host.send("no-such-session", "hello").unwrap_err();
    assert!(!send_error.is_empty(), "a send to a session that does not exist fails, and says why");

    // a send to a session that is there works
    let first = host.start(&writer.id).unwrap();
    assert!(host.send(&first, "hello").is_ok(), "a send to a live session is accepted");

    // an agent with two live sessions is found by the newest, and another agent's session is not taken for it
    let second = host.start(&writer.id).unwrap();
    assert_ne!(first, second);
    let found = host.session_of(&writer.id).expect("the agent has live sessions");
    assert_eq!(found.0, second, "the newest live session is the one a hand-off is put to");
    assert!(host.session_of(&other.id).is_none(), "an agent with no session has none");
    assert!(host.session_of("no-such-agent").is_none());

    // the agent of a session is the one it was started as, and a session that is not there has none
    assert_eq!(host.agent_of(&first).as_deref(), Some(writer.id.as_str()));
    assert_eq!(host.agent_of(&second).as_deref(), Some(writer.id.as_str()));
    assert!(host.agent_of("no-such-session").is_none());
}
