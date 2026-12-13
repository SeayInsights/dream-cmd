//! The supervisor as the shipped app holds it (work order 2e5a9944): built from the app's data directory, with the real
//! Claude backend over the stand-in `claude`, the real approval gate and the real log, reached only through the functions the
//! webview's commands call.

mod support;

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use dream_command_lib::app_supervisor::{AppSupervisor, SessionError};
use dream_command_lib::commands::audit_log::log_path;
use dream_command_lib::gate::Gate;
use dream_command_lib::supervisor::claude::{Approvals, ClaudeOptions};
use dream_command_lib::supervisor::protocol::{Event, EventKind, SessionState};
use support::{count, fake_claude, pid_in, process_alive, wait_gone, wait_until, words, Dir};

const LIMIT: Duration = Duration::from_secs(30);

struct App {
    app: AppSupervisor,
    work: std::path::PathBuf,
    dir: Dir,
}

fn open_in(dir: &Path, asking: bool) -> Result<AppSupervisor, SessionError> {
    let options = ClaudeOptions { program: fake_claude(), approvals: if asking { Approvals::AskHost } else { Approvals::Refuse }, ..ClaudeOptions::default() };
    AppSupervisor::open(dir, options, Arc::new(Gate::new(dir)))
}

fn app(asking: bool) -> App {
    let dir = Dir::new();
    let work = dir.path().join("work");
    std::fs::create_dir(&work).unwrap();
    App { app: open_in(dir.path(), asking).unwrap(), work, dir }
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
fn a_session_started_in_the_app_replies_and_is_found_suspended_and_resumable_after_a_restart() {
    let mut a = app(false);
    let id = a.start();
    assert_eq!(a.say(&id, "say hello brave world"), "hello brave world ");
    let listed = a.app.list().unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!((listed[0].session_id.as_str(), listed[0].backend.as_str(), listed[0].state), (id.as_str(), "claude", SessionState::Idle));

    // the app is closed and opened again on the same data directory
    a.app.shutdown();
    drop(std::mem::replace(&mut a.app, open_in(a.dir.path(), false).unwrap()));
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
    assert_eq!(a.app.list().unwrap().len(), 3, "a refused start leaves no session behind");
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
fn shutting_down_ends_the_process_of_a_session_and_leaves_it_to_resume() {
    let mut a = app(false);
    let id = a.start();
    let pid = pid_in(&a.say(&id, "pid"), "pid=");
    assert!(process_alive(pid));
    a.app.shutdown();
    wait_gone(pid);
    drop(std::mem::replace(&mut a.app, open_in(a.dir.path(), false).unwrap()));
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
        EventKind::ApprovalRequested { request_id, tool } => Some((request_id.clone(), tool.clone())),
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
    for path in ["src/lib.rs", "src/commands/sessions.rs", "src/app_supervisor.rs"] {
        let code = code_of(path);
        for word in ["handle_json", "AllowAlways", "allow_always", "AlwaysScope", "Loopback"] {
            assert!(!code.contains(word), "{path} mentions {word}");
        }
    }
    let commands = code_of("src/commands/sessions.rs");
    let handlers: Vec<&str> = commands.lines().filter_map(|l| l.trim().strip_prefix("pub async fn ")).filter_map(|l| l.split('(').next()).collect();
    assert_eq!(handlers, ["session_list", "session_start", "session_send", "session_interrupt", "session_answer", "session_end", "session_resume", "session_replay"]);
    let lib = code_of("src/lib.rs");
    for name in handlers {
        assert!(lib.contains(&format!("{name},")), "{name} is not registered in lib.rs");
    }
}
