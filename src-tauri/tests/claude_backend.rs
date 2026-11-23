//! The Claude backend run as a supervisor backend (work order 5180c9e9, ADR 0018): real processes (the stand-in
//! `claude` of `examples/fake_claude.rs`, which speaks the lines the real CLI printed), the real supervisor and its
//! real log, reached through the JSON loopback. `claude_real.rs` runs the same against the installed CLI.

mod support;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use dream_command_lib::supervisor::backend::{BackendEvent, BackendFactory, StartSpec};
use dream_command_lib::supervisor::claude::{Approvals, ClaudeFactory, ClaudeOptions};
use dream_command_lib::supervisor::protocol::{Event, EventKind, Outcome, RejectCode, SessionState};
use dream_command_lib::supervisor::{system_clock, Loopback, Supervisor};
use serde_json::json;
use support::{count, fake_claude, pid_in, types, wait_gone, wait_until, words, Dir, Rig, WAIT};

/// The rigs of this file: a supervisor whose backend is the real one over the stand-in `claude`.
trait Fake {
    fn fake() -> Rig;
    fn fake_asking() -> Rig;
}

impl Fake for Rig {
    fn fake() -> Rig {
        Rig::with(ClaudeOptions { program: fake_claude(), ..ClaudeOptions::default() })
    }

    fn fake_asking() -> Rig {
        Rig::with(ClaudeOptions { program: fake_claude(), approvals: Approvals::AskHost, ..ClaudeOptions::default() })
    }
}

impl Rig {
    fn wait_log_20(&self, id: &str, what: &str, done: impl Fn(&[Event]) -> bool) -> Vec<Event> {
        self.wait_log(id, what, WAIT, done)
    }
}

// ---- a turn -------------------------------------------------------------------------------------------------------

#[test]
fn a_turn_runs_in_a_real_process_and_its_words_and_its_end_are_recorded_in_order() {
    let rig = Rig::fake();
    rig.start("s1");
    let turn = rig.turn("s1", "say hello brave world");
    assert_eq!(words(&turn), "hello brave world ");
    let kinds = types(&turn);
    assert_eq!(kinds.first().map(String::as_str), Some("message_sent"));
    assert_eq!(kinds.last().map(String::as_str), Some("turn_ended"), "{kinds:?}");
    assert!(kinds[1..kinds.len() - 1].iter().all(|k| k == "agent_text"), "{kinds:?}");
    assert!(matches!(turn.last().unwrap().kind, EventKind::TurnEnded { ok: true, reason: None }));
    assert_eq!(rig.state("s1"), Some(SessionState::Idle));
    // a second turn goes to the same process
    assert_eq!(rig.said("s1", "say again"), "again ");
}

#[test]
fn what_is_not_ascii_arrives_whole() {
    let rig = Rig::fake();
    rig.start("s1");
    assert_eq!(rig.said("s1", "say héllo 🦜 wörld 名前"), "héllo 🦜 wörld 名前 ");
}

#[test]
fn streamed_words_reach_the_log_in_a_few_events_and_none_is_lost() {
    let rig = Rig::fake();
    rig.start("s1");
    let turn = rig.turn("s1", "flood 3000");
    let expected: String = (0..3000).map(|i| format!("w{i} ")).collect();
    assert_eq!(words(&turn), expected, "every word, in order");
    // 3000 deltas arrive faster than the 1.5 ms an append costs (ADR 0017): they must not be 3000 events
    let events = count(&turn, "agent_text");
    assert!(events <= 40, "{events} agent_text events for 3000 deltas");
}

#[test]
fn a_message_of_exactly_the_limit_arrives_whole() {
    let rig = Rig::fake();
    rig.start("s1");
    let limit = 4 * 1024 * 1024;
    let text = format!("length {}", "x".repeat(limit - 7));
    assert_eq!(text.len(), limit);
    assert_eq!(rig.said("s1", &text), format!("length={limit}"));
}

#[test]
fn a_failed_turn_says_why_and_the_session_goes_on() {
    let rig = Rig::fake();
    rig.start("s1");
    let turn = rig.turn("s1", "fail");
    match &turn.last().unwrap().kind {
        EventKind::TurnEnded { ok: false, reason: Some(why) } => assert!(why.contains("model_not_found"), "{why}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(rig.state("s1"), Some(SessionState::Idle));
    assert_eq!(rig.said("s1", "say fine"), "fine ");
}

#[test]
fn lines_that_are_not_json_and_kinds_of_line_that_are_new_do_not_disturb_the_session() {
    let rig = Rig::fake();
    rig.start("s1");
    assert_eq!(rig.said("s1", "garbage"), "after-garbage");
    assert_eq!(rig.state("s1"), Some(SessionState::Idle));
}

#[test]
fn a_message_while_the_turn_runs_is_refused_and_does_not_reach_the_process() {
    let rig = Rig::fake();
    rig.start("s1");
    rig.ok(json!({"type": "send_message", "session_id": "s1", "from": "owner", "text": "hang"}));
    rig.wait_log_20("s1", "the turn to begin", |l| words(l).contains("working"));
    let (code, _) = rig.refused(json!({"type": "send_message", "session_id": "s1", "from": "owner", "text": "say too soon"}));
    assert_eq!(code, RejectCode::WrongState);
    rig.ok(json!({"type": "interrupt", "session_id": "s1"}));
    rig.wait_log_20("s1", "the turn to end", |l| count(l, "turn_ended") == 1);
    // nothing of the refused message was run: the next turn says only its own words
    assert_eq!(rig.said("s1", "say after"), "after ");
}

// ---- the process the backend starts -------------------------------------------------------------------------------

#[test]
fn the_process_is_given_the_arguments_of_a_new_session_and_nothing_that_would_prompt() {
    let rig = Rig::fake();
    rig.start("s1");
    let said = rig.said("s1", "args");
    assert!(said.contains("-p --input-format stream-json --output-format stream-json --verbose --include-partial-messages"), "{said}");
    assert!(said.contains("--session-id "), "{said}");
    assert!(said.contains("--permission-prompts none"), "{said}");
    assert!(!said.contains("--resume") && !said.contains("--permission-prompt-tool"), "{said}");
}

#[test]
fn the_process_starts_in_the_session_s_folder() {
    let rig = Rig::fake();
    rig.start("s1");
    let said = rig.said("s1", "cwd");
    let got = said.trim_start_matches("cwd:").replace('\\', "/");
    assert!(got.eq_ignore_ascii_case(&rig.work_text()) || got.ends_with("/work"), "{got} is not {}", rig.work_text());
}

#[test]
fn the_process_does_not_inherit_the_claude_variables_of_the_app_but_keeps_the_owner_s_configuration_dir() {
    let rig = Rig::fake();
    // the environment is built when the session's process is started, so the variables are set before the start
    std::env::set_var("CLAUDE_TEST_LEAK_5180C9E9", "1");
    std::env::set_var("CLAUDECODE", "1");
    std::env::set_var("CLAUDE_CONFIG_DIR", rig.work_text());
    rig.start("s1");
    std::env::remove_var("CLAUDE_TEST_LEAK_5180C9E9");
    std::env::remove_var("CLAUDECODE");
    std::env::remove_var("CLAUDE_CONFIG_DIR");
    let said = rig.said("s1", "env");
    assert_eq!(said, "env:CLAUDE_CONFIG_DIR", "only the configuration directory is passed on");
}

#[test]
fn a_folder_that_is_not_there_another_backend_and_a_program_that_is_not_found_are_refused_with_the_reason() {
    let rig = Rig::fake();
    let (code, message) = rig.refused(json!({"type": "start_session", "session_id": "a", "backend": "claude", "cwd": format!("{}/nowhere", rig.work_text())}));
    assert_eq!(code, RejectCode::BackendUnavailable);
    assert!(message.contains("does not exist"), "{message}");
    let (code, message) = rig.refused(json!({"type": "start_session", "session_id": "b", "backend": "codex", "cwd": rig.work_text()}));
    assert_eq!(code, RejectCode::BackendUnavailable);
    assert!(message.contains("claude"), "{message}");

    let lost = Rig::with(ClaudeOptions { program: PathBuf::from("a-claude-that-is-not-installed-5180"), ..ClaudeOptions::default() });
    let (code, message) = lost.refused(json!({"type": "start_session", "session_id": "c", "backend": "claude", "cwd": lost.work_text()}));
    assert_eq!(code, RejectCode::BackendUnavailable);
    assert!(message.contains("not found") && message.contains("PATH"), "{message}");
    assert!(types(&lost.log("c")).contains(&"backend_failed".to_string()), "the failure is in the log");
}

// ---- interrupt and approvals --------------------------------------------------------------------------------------

#[test]
fn an_interrupt_ends_the_turn_as_aborted_and_the_same_process_takes_the_next_turn() {
    let rig = Rig::fake();
    rig.start("s1");
    let pid = pid_in(&rig.said("s1", "pid"), "pid=");
    rig.ok(json!({"type": "send_message", "session_id": "s1", "from": "owner", "text": "hang"}));
    rig.wait_log_20("s1", "the turn to be running", |l| words(l).contains("working"));
    assert_eq!(rig.state("s1"), Some(SessionState::Running));
    let interrupted = rig.ok(json!({"type": "interrupt", "session_id": "s1"}));
    assert!(matches!(interrupted[0].kind, EventKind::Interrupted {}));
    let log = rig.wait_log_20("s1", "the aborted turn to end", |l| count(l, "turn_ended") == 2);
    match &log.last().unwrap().kind {
        EventKind::TurnEnded { ok: false, reason: Some(why) } => assert!(why.contains("aborted_streaming"), "{why}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(rig.state("s1"), Some(SessionState::Idle));
    assert_eq!(pid_in(&rig.said("s1", "pid"), "pid="), pid, "the process was not replaced");
}

#[test]
fn a_tool_that_asks_waits_for_the_owner_and_an_allowed_one_runs_with_its_own_input() {
    let rig = Rig::fake_asking();
    rig.start("s1");
    rig.ok(json!({"type": "send_message", "session_id": "s1", "from": "owner", "text": "ask Bash"}));
    let log = rig.wait_log_20("s1", "the request", |l| count(l, "approval_requested") == 1);
    assert!(matches!(&log.last().unwrap().kind, EventKind::ApprovalRequested { request_id, tool } if request_id == "fake-req-1" && tool == "Bash"));
    assert_eq!(rig.state("s1"), Some(SessionState::WaitingApproval));
    rig.ok(json!({"type": "answer_approval", "session_id": "s1", "request_id": "fake-req-1", "allow": true}));
    let log = rig.wait_log_20("s1", "the turn to end", |l| count(l, "turn_ended") == 1);
    assert_eq!(words(&log), "ran Bash input=echo hi", "the input the CLI sent is what is handed back");
    assert_eq!(rig.state("s1"), Some(SessionState::Idle));
}

#[test]
fn a_tool_the_owner_refuses_does_not_run_and_the_model_is_told_so() {
    let rig = Rig::fake_asking();
    rig.start("s1");
    rig.ok(json!({"type": "send_message", "session_id": "s1", "from": "owner", "text": "ask Edit"}));
    rig.wait_log_20("s1", "the request", |l| count(l, "approval_requested") == 1);
    rig.ok(json!({"type": "answer_approval", "session_id": "s1", "request_id": "fake-req-1", "allow": false}));
    let log = rig.wait_log_20("s1", "the turn to end", |l| count(l, "turn_ended") == 1);
    assert_eq!(words(&log), "refused Edit: The owner did not allow this.");
}

#[test]
fn without_the_prompt_tool_nothing_asks_and_the_cli_refuses_for_itself() {
    let rig = Rig::fake();
    rig.start("s1");
    let turn = rig.turn("s1", "ask Bash");
    assert_eq!(count(&turn, "approval_requested"), 0);
    assert_eq!(words(&turn), "auto-denied");
}

#[test]
fn a_request_of_the_cli_this_host_does_not_handle_is_answered_with_an_error_and_not_waited_on() {
    let rig = Rig::fake();
    rig.start("s1");
    assert_eq!(rig.said("s1", "unknown-request"), "answered:error");
}

#[test]
fn an_answer_to_a_request_that_is_not_waiting_is_an_error_at_the_backend() {
    let (backend, _events, _dir) = direct_backend("d1", false);
    let err = backend.answer_approval("never-asked", true).unwrap_err();
    assert!(err.contains("never-asked"), "{err}");
    backend.stop();
}

// ---- resume -------------------------------------------------------------------------------------------------------

#[test]
fn a_session_that_had_a_turn_is_resumed_by_its_id_and_one_that_never_had_one_is_started_again() {
    let rig = Rig::fake();
    rig.start("had");
    assert!(rig.said("had", "args").contains("--session-id "));
    rig.ok(json!({"type": "suspend", "session_id": "had"}));
    rig.ok(json!({"type": "resume", "session_id": "had"}));
    let said = rig.said("had", "args");
    assert!(said.contains("--resume "), "{said}");
    assert!(!said.contains("--session-id"), "{said}");

    rig.start("never");
    rig.ok(json!({"type": "suspend", "session_id": "never"}));
    rig.ok(json!({"type": "resume", "session_id": "never"}));
    let said = rig.said("never", "args");
    assert!(said.contains("--session-id "), "a session with no history cannot be resumed, so it is started: {said}");
    assert!(!said.contains("--resume"), "{said}");
}

#[test]
fn a_resume_the_cli_refuses_for_another_reason_is_refused_with_the_cli_s_words() {
    let rig = Rig::fake();
    rig.start("s1");
    rig.said("s1", "say hi");
    rig.ok(json!({"type": "suspend", "session_id": "s1"}));
    std::fs::write(rig.work.join(".fake-claude-resume-broken"), "x").unwrap();
    let (code, message) = rig.refused(json!({"type": "resume", "session_id": "s1"}));
    assert_eq!(code, RejectCode::BackendUnavailable);
    assert!(message.contains("authentication failed"), "{message}");
    assert!(message.contains("exit code 1"), "{message}");
    assert!(types(&rig.log("s1")).contains(&"backend_failed".to_string()));
}

#[test]
fn the_same_name_is_the_same_conversation_in_a_new_supervisor() {
    // the app closed and opened again: a new supervisor, the same log, and the CLI's own history found by the same id
    let mut rig = Rig::fake();
    rig.start("keep");
    rig.said("keep", "say before");
    rig.sup.shutdown();
    rig.sup = Supervisor::open(&rig.dir.log(), Arc::new(ClaudeFactory::new(ClaudeOptions { program: fake_claude(), ..ClaudeOptions::default() })), system_clock()).unwrap();
    rig.lb = Loopback::new(&rig.sup);
    assert_eq!(rig.state("keep"), Some(SessionState::Suspended), "a restart suspends and never starts");
    rig.ok(json!({"type": "resume", "session_id": "keep"}));
    assert!(rig.said("keep", "args").contains("--resume "));
}

// ---- a process that ends, a process that is stopped ---------------------------------------------------------------

#[test]
fn a_process_that_ends_on_its_own_is_a_backend_failure_with_its_exit_code_and_what_it_said() {
    let rig = Rig::fake();
    rig.start("s1");
    let turn = rig.turn("s1", "crash");
    let reason = match &turn.last().unwrap().kind {
        EventKind::BackendFailed { reason } => reason.clone(),
        other => panic!("{other:?}"),
    };
    assert!(reason.contains("exit code 3"), "{reason}");
    assert!(reason.contains("boom: something broke"), "{reason}");
    assert_eq!(count(&turn, "backend_failed"), 1, "one failure, not two");
    assert_eq!(rig.state("s1"), Some(SessionState::Suspended));
    // and the session can be resumed
    rig.ok(json!({"type": "resume", "session_id": "s1"}));
    assert!(rig.said("s1", "args").contains("--resume "));
}

#[test]
fn a_process_that_ends_cleanly_without_being_asked_is_still_a_failure() {
    let rig = Rig::fake();
    rig.start("s1");
    let turn = rig.turn("s1", "exit-clean");
    match &turn.last().unwrap().kind {
        EventKind::BackendFailed { reason } => assert!(reason.contains("without being asked") && reason.contains("exit code 0"), "{reason}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn ending_a_session_ends_its_process_and_everything_the_process_started() {
    let rig = Rig::fake();
    rig.start("s1");
    let said = rig.said("s1", "spawn-child");
    let (child, parent) = (pid_in(&said, "child="), pid_in(&said, "self="));
    assert!(support::process_alive(child) && support::process_alive(parent));
    rig.ok(json!({"type": "end", "session_id": "s1"}));
    wait_gone(parent);
    wait_gone(child);
}

#[test]
fn a_suspended_session_has_no_process() {
    let rig = Rig::fake();
    rig.start("s1");
    let pid = pid_in(&rig.said("s1", "pid"), "pid=");
    rig.ok(json!({"type": "suspend", "session_id": "s1"}));
    wait_gone(pid);
}

#[test]
fn a_line_over_the_limit_fails_the_session_and_ends_the_process() {
    let rig = Rig::fake();
    rig.start("s1");
    let pid = pid_in(&rig.said("s1", "pid"), "pid=");
    let turn = rig.turn("s1", "huge 17000000");
    match &turn.last().unwrap().kind {
        EventKind::BackendFailed { reason } => assert!(reason.contains("bytes") && reason.contains("16777216"), "{reason}"),
        other => panic!("{other:?}"),
    }
    wait_gone(pid);
}

#[test]
fn a_process_that_stopped_reading_blocks_only_the_message_to_it_and_end_still_ends_it() {
    let rig = Arc::new(Rig::fake());
    rig.start("s1");
    let pid = pid_in(&rig.said("s1", "pid"), "pid=");
    rig.said("s1", "stuck");
    // the process reads nothing more: a message this large cannot be written into the pipe
    let sender = {
        let r = rig.clone();
        std::thread::spawn(move || r.send_raw("s1", &format!("say {}", "x".repeat(3 * 1024 * 1024))))
    };
    rig.wait_log_20("s1", "the message to be logged", |l| count(l, "message_sent") == 3);
    std::thread::sleep(Duration::from_millis(200));
    let began = Instant::now();
    let ended = rig.ok(json!({"type": "end", "session_id": "s1"}));
    assert!(matches!(ended[0].kind, EventKind::SessionEnded { .. }));
    assert!(began.elapsed() < Duration::from_secs(5), "end waited {:?} behind the blocked write", began.elapsed());
    match sender.join().unwrap() {
        Outcome::Rejected { code, .. } => assert_eq!(code, RejectCode::BackendUnavailable),
        other => panic!("the blocked message was not told it failed: {other:?}"),
    }
    wait_gone(pid);
}

#[test]
fn an_interrupt_to_a_process_that_does_not_read_gives_up_and_stops_it_and_does_not_wait_for_ever() {
    let rig = Arc::new(Rig::fake());
    rig.start("s1");
    let pid = pid_in(&rig.said("s1", "pid"), "pid=");
    rig.said("s1", "stuck");
    let sender = {
        let r = rig.clone();
        std::thread::spawn(move || r.send_raw("s1", &format!("say {}", "x".repeat(3 * 1024 * 1024))))
    };
    rig.wait_log_20("s1", "the message to be logged", |l| count(l, "message_sent") == 3);
    std::thread::sleep(Duration::from_millis(200));
    let began = Instant::now();
    let (code, message) = rig.refused(json!({"type": "interrupt", "session_id": "s1"}));
    assert_eq!(code, RejectCode::BackendUnavailable);
    assert!(message.contains("not taking its input"), "{message}");
    assert!(began.elapsed() < Duration::from_secs(12), "{:?}", began.elapsed());
    wait_gone(pid);
    let _ = sender.join();
}

#[test]
fn two_sessions_at_once_have_two_processes_and_do_not_disturb_each_other() {
    let rig = Arc::new(Rig::fake());
    let mut threads = Vec::new();
    for n in 0..4 {
        let r = rig.clone();
        threads.push(std::thread::spawn(move || {
            let id = format!("s{n}");
            r.start(&id);
            let pid = pid_in(&r.said(&id, "pid"), "pid=");
            assert_eq!(r.said(&id, &format!("say session {n} first")), format!("session {n} first "));
            assert_eq!(r.said(&id, &format!("say session {n} second")), format!("session {n} second "));
            pid
        }));
    }
    let pids: Vec<u32> = threads.into_iter().map(|t| t.join().unwrap()).collect();
    let mut sorted = pids.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(sorted.len(), 4, "{pids:?}");
}

// ---- the backend on its own ---------------------------------------------------------------------------------------

type Events = Arc<Mutex<Vec<BackendEvent>>>;

fn direct_backend(session: &str, resume: bool) -> (Arc<dyn dream_command_lib::supervisor::backend::SessionBackend>, Events, Dir) {
    direct_backend_with(ClaudeOptions { program: fake_claude(), ..ClaudeOptions::default() }, session, resume)
}

fn direct_backend_with(options: ClaudeOptions, session: &str, resume: bool) -> (Arc<dyn dream_command_lib::supervisor::backend::SessionBackend>, Events, Dir) {
    let dir = Dir::new();
    let events: Events = Arc::new(Mutex::new(Vec::new()));
    let sink_events = events.clone();
    let sink: dream_command_lib::supervisor::backend::BackendSink = Arc::new(move |e| sink_events.lock().unwrap().push(e));
    let factory = ClaudeFactory::new(options);
    let spec = StartSpec { session_id: session.to_string(), backend: "claude".to_string(), cwd: dir.text(), resume };
    let backend = factory.start(&spec, sink).unwrap_or_else(|e| panic!("did not start: {e}"));
    (backend, events, dir)
}

fn text_so_far(events: &Events) -> String {
    events.lock().unwrap().iter().filter_map(|e| if let BackendEvent::Text(t) = e { Some(t.clone()) } else { None }).collect()
}

#[test]
fn a_backend_that_is_dropped_ends_its_process_and_one_that_is_stopped_refuses_everything_after() {
    let (backend, events, _dir) = direct_backend("d1", false);
    backend.send("pid").unwrap();
    wait_until("the process to answer", WAIT, || text_so_far(&events).contains("pid="));
    let pid = pid_in(&text_so_far(&events), "pid=");
    assert!(support::process_alive(pid));
    backend.stop();
    backend.stop();
    assert!(backend.send("say no").is_err());
    assert!(backend.interrupt().is_err());
    assert!(backend.answer_approval("x", true).is_err());
    wait_gone(pid);

    let (backend, events, _dir2) = direct_backend("d2", false);
    backend.send("pid").unwrap();
    wait_until("the process to answer", WAIT, || text_so_far(&events).contains("pid="));
    let pid = pid_in(&text_so_far(&events), "pid=");
    drop(backend);
    wait_gone(pid);
}

#[test]
fn a_stopped_backend_says_nothing_more_not_even_that_its_process_ended() {
    let (backend, events, _dir) = direct_backend("d3", false);
    backend.send("pid").unwrap();
    wait_until("the process to answer", WAIT, || text_so_far(&events).contains("pid="));
    let seen = events.lock().unwrap().len();
    backend.stop();
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(events.lock().unwrap().len(), seen, "{:?}", events.lock().unwrap());
    assert!(!events.lock().unwrap().iter().any(|e| matches!(e, BackendEvent::Failed(_))));
}

#[test]
fn the_text_of_a_turn_comes_before_its_end_whatever_the_batching() {
    let (backend, events, _dir) = direct_backend("d4", false);
    backend.send("flood 500").unwrap();
    wait_until("the turn to end", WAIT, || events.lock().unwrap().iter().any(|e| matches!(e, BackendEvent::TurnEnded { .. })));
    let log = events.lock().unwrap().clone();
    let end = log.iter().position(|e| matches!(e, BackendEvent::TurnEnded { .. })).unwrap();
    assert_eq!(end, log.len() - 1, "nothing is said after the turn's end: {:?}", &log[end..]);
    let said: String = log[..end].iter().map(|e| if let BackendEvent::Text(t) = e { t.as_str() } else { panic!("{e:?}") }).collect();
    assert_eq!(said, (0..500).map(|i| format!("w{i} ")).collect::<String>());
    backend.stop();
}

fn requests_so_far(events: &Events) -> Vec<String> {
    events.lock().unwrap().iter().filter_map(|e| if let BackendEvent::ApprovalRequested { request_id, .. } = e { Some(request_id.clone()) } else { None }).collect()
}

fn turns_ended(events: &Events) -> usize {
    events.lock().unwrap().iter().filter(|e| matches!(e, BackendEvent::TurnEnded { .. })).count()
}

#[test]
fn a_request_is_answered_once_and_not_after_its_turn_has_ended() {
    let asking = ClaudeOptions { program: fake_claude(), approvals: Approvals::AskHost, ..ClaudeOptions::default() };
    let (backend, events, _dir) = direct_backend_with(asking, "d5", false);
    backend.send("ask Bash").unwrap();
    wait_until("the first request", WAIT, || requests_so_far(&events).len() == 1);
    backend.answer_approval("fake-req-1", true).unwrap();
    assert!(backend.answer_approval("fake-req-1", true).is_err(), "a request cannot be answered twice");
    wait_until("the first turn to end", WAIT, || turns_ended(&events) == 1);

    // a request the turn ended without (the owner interrupted instead of answering) is no longer waiting
    backend.send("ask Bash").unwrap();
    wait_until("the second request", WAIT, || requests_so_far(&events).len() == 2);
    backend.interrupt().unwrap();
    wait_until("the aborted turn to end", WAIT, || turns_ended(&events) == 2);
    let err = backend.answer_approval("fake-req-2", true).unwrap_err();
    assert!(err.contains("fake-req-2"), "{err}");
    backend.stop();
}

#[test]
fn what_was_said_before_a_request_is_recorded_before_it() {
    let rig = Rig::fake_asking();
    rig.start("s1");
    rig.ok(json!({"type": "send_message", "session_id": "s1", "from": "owner", "text": "say-then-ask Bash"}));
    let log = rig.wait_log_20("s1", "the request", |l| count(l, "approval_requested") == 1 || count(l, "backend_failed") == 1);
    assert_eq!(count(&log, "backend_failed"), 0, "the words held back came after the request, which the log refuses: {:?}", types(&log));
    let request_at = types(&log).iter().position(|t| t == "approval_requested").unwrap();
    assert_eq!(words(&log[..request_at]), "first second ", "{:?}", types(&log));
    assert_eq!(rig.state("s1"), Some(SessionState::WaitingApproval));
}

#[test]
fn words_that_are_held_go_out_when_their_window_ends_and_not_only_when_something_else_happens() {
    let rig = Rig::fake();
    rig.start("s1");
    rig.ok(json!({"type": "send_message", "session_id": "s1", "from": "owner", "text": "hang2"}));
    // the second word was held by the batching; nothing else is said until the turn is interrupted, so only the window can send it
    rig.wait_log_20("s1", "the held word", |l| words(l) == "one two ");
    assert_eq!(rig.state("s1"), Some(SessionState::Running));
    rig.ok(json!({"type": "interrupt", "session_id": "s1"}));
    rig.wait_log_20("s1", "the turn to end", |l| count(l, "turn_ended") == 1);
}

#[test]
fn a_backend_that_has_failed_has_ended_its_process_without_waiting_to_be_stopped() {
    let (backend, events, _dir) = direct_backend("d6", false);
    backend.send("pid").unwrap();
    wait_until("the process to answer", WAIT, || text_so_far(&events).contains("pid="));
    let pid = pid_in(&text_so_far(&events), "pid=");
    backend.send("huge 17000000").unwrap();
    wait_until("the failure", WAIT, || events.lock().unwrap().iter().any(|e| matches!(e, BackendEvent::Failed(_))));
    // nobody called stop: the backend ended the process itself
    wait_gone(pid);
}

#[test]
fn a_message_that_takes_longer_to_write_than_a_control_request_may_wait_is_not_failed_for_it() {
    let rig = Rig::fake();
    rig.start("s1");
    rig.said("s1", "slowread");
    // the process reads nothing for seven seconds; a turn's message is written when it does, and is not given up on at five
    let began = Instant::now();
    match rig.send_raw("s1", &format!("say {}", "x".repeat(1024 * 1024))) {
        Outcome::Ok { .. } => {}
        other => panic!("the message was failed after {:?}: {other:?}", began.elapsed()),
    }
    assert!(began.elapsed() > Duration::from_secs(6), "the write did not have to wait: {:?}", began.elapsed());
    rig.wait_log_20("s1", "the turn to end", |l| count(l, "turn_ended") == 2);
    assert_eq!(rig.state("s1"), Some(SessionState::Idle));
}
