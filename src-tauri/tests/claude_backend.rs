//! The Claude backend run as a supervisor backend (work order 5180c9e9, ADR 0018): real processes (the stand-in
//! `claude` of `examples/fake_claude.rs`, which speaks the lines the real CLI printed), the real supervisor and its
//! real log, reached by its JSON entry point (`handle_json`, the text the loopback passes on). `claude_real.rs` runs the same against the installed CLI.

mod support;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use dream_command_lib::supervisor::backend::{BackendEvent, BackendFactory, SessionBackend, StartSpec};
use dream_command_lib::supervisor::claude::{Approvals, ClaudeFactory, ClaudeOptions};
use dream_command_lib::supervisor::protocol::{Event, EventKind, Outcome, RejectCode, SessionState};
use dream_command_lib::supervisor::{system_clock, Loopback, Supervisor};
use serde_json::json;
use support::{count, fake_claude, in_thread, pid_in, types, wait_gone, wait_until, within, words, Dir, Rig, WAIT};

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

/// The variables of the process that name Claude, taken away and put back, so that what a test sets is all the CLI could inherit and what
/// the test's own host (these tests are run from inside Claude Code too) has set does not decide the answer. One test at a time: the
/// environment is the process's.
static CLAUDE_ENVIRONMENT: Mutex<()> = Mutex::new(());

/// Puts the variables back when it is dropped, so that a test that fails in between does not leave the process without them.
struct Restore(Vec<(std::ffi::OsString, std::ffi::OsString)>);

/// Takes the variables a test set away again when it is over, also when it panics.
struct TakeAway(Vec<String>);

impl Drop for TakeAway {
    fn drop(&mut self) {
        for name in &self.0 {
            std::env::remove_var(name);
        }
    }
}

impl Drop for Restore {
    fn drop(&mut self) {
        for (name, value) in &self.0 {
            std::env::set_var(name, value);
        }
    }
}

fn with_environment(set: &[(&str, &str)], run: impl FnOnce(&Rig) -> String) -> String {
    let _alone = CLAUDE_ENVIRONMENT.lock().unwrap_or_else(|e| e.into_inner());
    with_environment_held(set, run)
}

/// `with_environment` for a caller that holds the lock already.
fn with_environment_held(set: &[(&str, &str)], run: impl FnOnce(&Rig) -> String) -> String {
    let kept: Vec<(std::ffi::OsString, std::ffi::OsString)> = std::env::vars_os().filter(|(k, _)| { let up = k.to_string_lossy().to_uppercase(); up.starts_with("CLAUDE") || up.starts_with("ANTHROPIC") }).collect();
    let _put_back = Restore(kept.clone());
    for (name, _) in &kept {
        std::env::remove_var(name);
    }
    let rig = Rig::fake();
    // the environment is built when a session's process is started (a new one, a resumed one, the probe for a resume), so the variables are
    // set for as long as the test runs and taken away when it is over
    for (name, value) in set {
        std::env::set_var(name, value);
    }
    // dropped before `_put_back`, so a test that panics leaves neither its variables nor the removal of the app's own
    let _taken_away = TakeAway(set.iter().map(|(name, _)| name.to_string()).collect());
    run(&rig)
}

fn started_with_only(set: &[(&str, &str)], ask: impl FnOnce(&Rig) -> String) -> String {
    with_environment(set, |rig| {
        rig.start("s1");
        ask(rig)
    })
}

#[test]
fn the_process_does_not_inherit_the_claude_variables_of_the_app_but_keeps_the_owner_s_configuration_dir() {
    // two markers of a host, and what the owner sets to configure the CLI
    let work = std::env::temp_dir().to_string_lossy().replace('\\', "/");
    let said = started_with_only(
        &[("CLAUDECODE", "1"), ("CLAUDE_CODE_SESSION_ID", "x"), ("CLAUDE_CONFIG_DIR", work.as_str()), ("CLAUDE_CODE_OAUTH_TOKEN", "the owner's own login")],
        |rig| rig.said("s1", "env"),
    );
    assert_eq!(said, "env:CLAUDE_CODE_OAUTH_TOKEN,CLAUDE_CONFIG_DIR", "the markers of a host are not passed on and the owner's configuration is");
}

#[test]
fn the_markers_a_newer_cli_sets_in_a_host_are_not_inherited_either() {
    // seen set in the environment the app was started from, by a Claude Code host (the names are all that is known of them): a session of this app
    // does not pass them on, and another name of the same family is kept as before (what it is, is work order 9de0f913)
    let said = started_with_only(
        &[("CLAUDE_CODE_HOST_HONORS_DEFAULT_TO_NO_IN_DIFF", "1"), ("CLAUDE_CODE_STARTER_READS_FOLDER_SETTINGS", "1"), ("CLAUDE_CODE_HOST_CREDS_FILE", "a marker since 9de0f913"), ("CLAUDE_CODE_HOST_OWNED_CONFIG_DIR", "a marker since 9de0f913"), ("CLAUDE_CODE_STARTER_MAY_HOLD_CONNECTOR_FILE", "a marker since 9de0f913"), ("CLAUDE_CODE_OAUTH_TOKEN", "the owner's own login")],
        |rig| rig.said("s1", "env"),
    );
    // the five markers are not passed on (three since work order 9de0f913); the owner's login is
    assert_eq!(said, "env:CLAUDE_CODE_OAUTH_TOKEN", "the markers of a host a newer CLI sets are not passed on, and what the owner configured is");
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
    assert!(message.contains("it was not found (is Claude Code installed, and is it on the PATH?)"), "{message}");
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
fn an_interrupt_the_cli_refuses_fails_the_session_with_the_cli_s_words_and_does_not_look_done() {
    // the log says `interrupted` when the backend took the request; the CLI's error answer to it is not dropped: the turn goes
    // on, so the session is failed (and can be resumed) with the reason the CLI gave
    let rig = Rig::fake();
    rig.start("s1");
    rig.ok(json!({"type": "send_message", "session_id": "s1", "from": "owner", "text": "hang-refuse"}));
    rig.wait_log_20("s1", "the turn to be running", |l| words(l).contains("working"));
    let interrupted = rig.ok(json!({"type": "interrupt", "session_id": "s1"}));
    assert!(matches!(interrupted[0].kind, EventKind::Interrupted {}));
    let log = rig.wait_log_20("s1", "the refusal to be recorded", |l| count(l, "backend_failed") == 1);
    match &log.last().unwrap().kind {
        EventKind::BackendFailed { reason } => assert!(reason.contains("refused") && reason.contains("no turn can be interrupted now"), "{reason}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(rig.state("s1"), Some(SessionState::Suspended));
}

#[test]
fn a_tool_that_asks_waits_for_the_owner_and_an_allowed_one_runs_with_its_own_input() {
    let rig = Rig::fake_asking();
    rig.start("s1");
    rig.ok(json!({"type": "send_message", "session_id": "s1", "from": "owner", "text": "ask Bash"}));
    let log = rig.wait_log_20("s1", "the request", |l| count(l, "approval_requested") == 1);
    assert!(matches!(&log.last().unwrap().kind, EventKind::ApprovalRequested { request_id, tool, .. } if request_id == "fake-req-1" && tool == "Bash"));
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
    // the CLI prints a long JSON line on stdout before its words: that line is not the reason
    assert!(!message.contains("\"type\""), "{message}");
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
        in_thread(move || r.send_raw("s1", &format!("say {}", "x".repeat(3 * 1024 * 1024))))
    };
    rig.wait_log_20("s1", "the message to be logged", |l| count(l, "message_sent") == 3);
    std::thread::sleep(Duration::from_millis(200));
    let began = Instant::now();
    let ended = rig.ok(json!({"type": "end", "session_id": "s1"}));
    assert!(matches!(ended[0].kind, EventKind::SessionEnded { .. }));
    assert!(began.elapsed() < Duration::from_secs(5), "end waited {:?} behind the blocked write", began.elapsed());
    match within(&sender, WAIT, "the blocked message to be told it failed") {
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
        in_thread(move || r.send_raw("s1", &format!("say {}", "x".repeat(3 * 1024 * 1024))))
    };
    rig.wait_log_20("s1", "the message to be logged", |l| count(l, "message_sent") == 3);
    std::thread::sleep(Duration::from_millis(200));
    let began = Instant::now();
    let interrupt = {
        let r = rig.clone();
        in_thread(move || r.refused(json!({"type": "interrupt", "session_id": "s1"})))
    };
    let (code, message) = within(&interrupt, Duration::from_secs(20), "the interrupt of a process that does not read");
    assert_eq!(code, RejectCode::BackendUnavailable);
    assert!(message.contains("the process is not taking its input: end the session"), "{message}");
    assert!(began.elapsed() < Duration::from_secs(12), "{:?}", began.elapsed());
    wait_gone(pid);
    let _ = within(&sender, WAIT, "the blocked message to be told it failed");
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
    let spec = StartSpec { session_id: session.to_string(), backend: "claude".to_string(), cwd: dir.text(), resume, had_messages: false, agent_id: None, model: None };
    let backend = factory.start(&spec, sink).unwrap_or_else(|e| panic!("did not start: {e}"));
    (backend, events, dir)
}

fn text_so_far(events: &Events) -> String {
    events.lock().unwrap().iter().filter_map(|e| if let BackendEvent::Text(t) = e { Some(t.clone()) } else { None }).collect()
}

#[test]
fn a_backend_that_is_dropped_ends_its_process_and_one_that_is_stopped_refuses_everything_after() {
    let (backend, events, _dir) = direct_backend("d1", false);
    send_within(&backend, "pid").unwrap();
    wait_until("the process to answer", WAIT, || text_so_far(&events).contains("pid="));
    let pid = pid_in(&text_so_far(&events), "pid=");
    assert!(support::process_alive(pid));
    backend.stop();
    backend.stop();
    assert!(send_within(&backend, "say no").is_err());
    assert!(backend.interrupt().is_err());
    assert!(backend.answer_approval("x", true).is_err());
    wait_gone(pid);

    let (backend, events, _dir2) = direct_backend("d2", false);
    send_within(&backend, "pid").unwrap();
    wait_until("the process to answer", WAIT, || text_so_far(&events).contains("pid="));
    let pid = pid_in(&text_so_far(&events), "pid=");
    drop(backend);
    wait_gone(pid);
}

#[test]
fn a_stopped_backend_says_nothing_more_not_even_that_its_process_ended() {
    let (backend, events, _dir) = direct_backend("d3", false);
    send_within(&backend, "pid").unwrap();
    wait_until("the process to answer", WAIT, || text_so_far(&events).contains("pid="));
    let seen = events.lock().unwrap().len();
    backend.stop();
    std::thread::sleep(Duration::from_millis(500));
    // a copy, so that a failing assertion does not lock the events a second time to describe them (it would wait for itself)
    let now = events.lock().unwrap().clone();
    assert_eq!(now.len(), seen, "{now:?}");
    assert!(!now.iter().any(|e| matches!(e, BackendEvent::Failed(_))), "{now:?}");
}

#[test]
fn the_text_of_a_turn_comes_before_its_end_whatever_the_batching() {
    let (backend, events, _dir) = direct_backend("d4", false);
    send_within(&backend, "flood 500").unwrap();
    wait_until("the turn to end", WAIT, || events.lock().unwrap().iter().any(|e| matches!(e, BackendEvent::TurnEnded { .. })));
    let log = events.lock().unwrap().clone();
    let end = log.iter().position(|e| matches!(e, BackendEvent::TurnEnded { .. })).unwrap();
    assert_eq!(end, log.len() - 1, "nothing is said after the turn's end: {:?}", &log[end..]);
    let said: String = log[..end].iter().map(|e| if let BackendEvent::Text(t) = e { t.as_str() } else { panic!("{e:?}") }).collect();
    assert_eq!(said, (0..500).map(|i| format!("w{i} ")).collect::<String>());
    backend.stop();
}

/// Hands a message to a backend with a limit: a writer that never finishes fails the test, and does not hang the run.
fn send_within(backend: &Arc<dyn SessionBackend>, text: &str) -> Result<(), String> {
    let (backend, said) = (backend.clone(), text.to_string());
    within(&in_thread(move || backend.send(&said)), Duration::from_secs(45), &format!("handing {text:?} to the backend"))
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
    send_within(&backend, "ask Bash").unwrap();
    wait_until("the first request", WAIT, || requests_so_far(&events).len() == 1);
    backend.answer_approval("fake-req-1", true).unwrap();
    assert!(backend.answer_approval("fake-req-1", true).is_err(), "a request cannot be answered twice");
    wait_until("the first turn to end", WAIT, || turns_ended(&events) == 1);

    // a request the turn ended without (the owner interrupted instead of answering) is no longer waiting
    send_within(&backend, "ask Bash").unwrap();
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
    send_within(&backend, "pid").unwrap();
    wait_until("the process to answer", WAIT, || text_so_far(&events).contains("pid="));
    let pid = pid_in(&text_so_far(&events), "pid=");
    send_within(&backend, "huge 17000000").unwrap();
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

// ---- what the review of this work order found ---------------------------------------------------------------------

fn reason_of(events: &[Event]) -> String {
    match &events.iter().find(|e| matches!(e.kind, EventKind::BackendFailed { .. })).expect("the backend failed").kind {
        EventKind::BackendFailed { reason } => reason.clone(),
        _ => unreachable!(),
    }
}

#[test]
fn an_interrupt_while_the_cli_waits_for_an_approval_ends_the_turn_and_the_session_goes_on() {
    let rig = Rig::fake_asking();
    rig.start("s1");
    rig.ok(json!({"type": "send_message", "session_id": "s1", "from": "owner", "text": "ask Bash"}));
    rig.wait_log_20("s1", "the request", |l| count(l, "approval_requested") == 1);
    rig.ok(json!({"type": "interrupt", "session_id": "s1"}));
    let log = rig.wait_log_20("s1", "the turn to end", |l| count(l, "turn_ended") + count(l, "backend_failed") >= 1);
    assert_eq!(count(&log, "backend_failed"), 0, "the CLI's withdrawal and its aborted result failed the session: {:?}", types(&log));
    match &log.last().unwrap().kind {
        EventKind::TurnEnded { ok: false, reason: Some(why) } => assert!(why.contains("aborted_tools"), "{why}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(rig.state("s1"), Some(SessionState::Idle));
    assert_eq!(rig.said("s1", "say after"), "after ");
}

#[test]
fn two_requests_at_once_are_put_to_the_owner_one_at_a_time_and_each_gets_its_own_input() {
    let rig = Rig::fake_asking();
    rig.start("s1");
    rig.ok(json!({"type": "send_message", "session_id": "s1", "from": "owner", "text": "ask2"}));
    rig.wait_log_20("s1", "the first request", |l| count(l, "approval_requested") == 1);
    std::thread::sleep(Duration::from_millis(300));
    let log = rig.log("s1");
    assert_eq!(count(&log, "approval_requested"), 1, "the second request was put to the owner while the first was out: {:?}", types(&log));
    assert_eq!(count(&log, "backend_failed"), 0);
    rig.ok(json!({"type": "answer_approval", "session_id": "s1", "request_id": "fake-req-1", "allow": true}));
    let log = rig.wait_log_20("s1", "the second request", |l| count(l, "approval_requested") == 2 || count(l, "backend_failed") == 1);
    assert_eq!(count(&log, "backend_failed"), 0, "{:?}", types(&log));
    assert!(matches!(&log.last().unwrap().kind, EventKind::ApprovalRequested { request_id, .. } if request_id == "fake-req-2"), "{:?}", types(&log));
    assert_eq!(rig.state("s1"), Some(SessionState::WaitingApproval));
    rig.ok(json!({"type": "answer_approval", "session_id": "s1", "request_id": "fake-req-2", "allow": true}));
    let log = rig.wait_log_20("s1", "the turn to end", |l| count(l, "turn_ended") == 1);
    assert_eq!(words(&log), "fake-req-1=echo fake-req-1 fake-req-2=echo fake-req-2");
}

#[test]
fn a_session_whose_conversation_the_cli_no_longer_has_is_not_quietly_replaced_by_an_empty_one() {
    let rig = Rig::fake();
    rig.start("s1");
    rig.said("s1", "say hello");
    rig.ok(json!({"type": "suspend", "session_id": "s1"}));
    std::fs::remove_dir_all(rig.work.join(".fake-claude")).unwrap();
    let (code, message) = rig.refused(json!({"type": "resume", "session_id": "s1"}));
    assert_eq!(code, RejectCode::BackendUnavailable);
    assert!(message.contains("no longer has the conversation"), "{message}");
    assert!(message.contains("end this session and start another"), "{message}");
    assert!(types(&rig.log("s1")).contains(&"backend_failed".to_string()), "it is in the log");
}

#[test]
fn the_question_whether_a_session_can_be_resumed_is_bounded_whatever_the_cli_does() {
    // a CLI that never answers: the question is given up on at its limit
    let rig = Arc::new(Rig::with(ClaudeOptions { program: fake_claude(), probe_timeout: Duration::from_secs(1), ..ClaudeOptions::default() }));
    rig.start("s1");
    rig.said("s1", "say hi");
    rig.ok(json!({"type": "suspend", "session_id": "s1"}));
    std::fs::write(rig.work.join(".fake-claude-resume-hang"), "x").unwrap();
    let began = Instant::now();
    let resume = {
        let r = rig.clone();
        in_thread(move || r.refused(json!({"type": "resume", "session_id": "s1"})))
    };
    let (code, message) = within(&resume, Duration::from_secs(20), "the question whether the session can be resumed");
    assert_eq!(code, RejectCode::BackendUnavailable);
    assert!(message.contains("did not say within 1 seconds"), "{message}");
    assert!(began.elapsed() < Duration::from_secs(8), "{:?}", began.elapsed());
}

#[test]
fn what_the_cli_left_running_does_not_hold_the_question_whether_a_session_can_be_resumed() {
    let rig = Rig::fake();
    rig.start("s1");
    rig.ok(json!({"type": "suspend", "session_id": "s1"}));
    // the CLI says there is no history, and leaves a process running that holds its output
    std::fs::write(rig.work.join(".fake-claude-resume-linger"), "x").unwrap();
    let began = Instant::now();
    rig.ok(json!({"type": "resume", "session_id": "s1"}));
    assert!(began.elapsed() < Duration::from_secs(10), "the resume waited for what the CLI had left running: {:?}", began.elapsed());
    assert_eq!(rig.said("s1", "say ok"), "ok ");
    // What it left running is ended too, not only not waited for (Dream Studio 63f99b9a: removing that was not caught). The leftover
    // writes a file after four seconds if it is still alive. Windows only: on Unix the leader's pid may be reused once it is reaped,
    // so nothing is ended after the fact there (ProcessTree::kill_after_exit) and the leftover does write it.
    #[cfg(windows)]
    {
        let woke = rig.work.join(".fake-claude-linger-woke");
        std::thread::sleep(Duration::from_secs(6));
        let alive = woke.exists();
        std::fs::remove_file(&woke).ok();
        assert!(!alive, "what the CLI left running after saying there is no history was still running");
    }
}

#[test]
fn the_end_of_what_a_dead_process_wrote_is_in_the_reason_and_the_reason_is_plain_text() {
    let rig = Rig::fake();
    rig.start("s1");
    let turn = rig.turn("s1", "noisy-crash");
    let reason = reason_of(&turn);
    assert!(reason.contains("FINAL-LINE: the reason the CLI died"), "the end of stderr was cut away: {reason}");
    assert!(reason.contains("exit code 3"), "{reason}");
    assert!(!reason.contains('\u{1b}'), "an escape sequence is in the log");
    assert!(!reason.contains("[cut]"), "the supervisor had to cut it: {} bytes", reason.len());
    assert!(reason.len() <= 4096, "{}", reason.len());
}

#[test]
fn words_held_when_the_process_dies_are_said_before_the_failure() {
    let rig = Rig::fake();
    rig.start("s1");
    let turn = rig.turn("s1", "two-then-crash");
    assert_eq!(words(&turn), "one two ", "{:?}", types(&turn));
    assert_eq!(types(&turn).last().map(String::as_str), Some("backend_failed"));
}

#[test]
fn a_last_line_with_no_line_ending_is_read_before_the_process_is_reported_gone() {
    let rig = Rig::fake();
    rig.start("s1");
    let turn = rig.turn("s1", "unterminated");
    assert_eq!(words(&turn), "tail-text", "{:?}", types(&turn));
    assert_eq!(types(&turn).last().map(String::as_str), Some("backend_failed"));
}

#[test]
fn a_process_that_closes_its_output_and_does_not_end_is_ended_after_a_grace_period() {
    let rig = Rig::fake();
    rig.start("s1");
    let pid = pid_in(&rig.said("s1", "pid"), "pid=");
    rig.ok(json!({"type": "send_message", "session_id": "s1", "from": "owner", "text": "close-output"}));
    let log = rig.wait_log_20("s1", "the failure", |l| count(l, "backend_failed") == 1);
    assert!(reason_of(&log).contains("without being asked"), "{}", reason_of(&log));
    wait_gone(pid);
}

#[test]
fn a_stopped_backend_says_nothing_more_while_its_process_is_still_talking() {
    // The thread that speaks for the process is held inside the sink on its first event, so that what the process goes on
    // saying piles up behind it; the backend is stopped; and then the thread is let go. Whatever it finds waiting is said
    // after the stop, and must not be handed on. (Counting what arrives after a stop without holding the thread would
    // depend on whether any output happened to be waiting at that moment.)
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::Condvar;
    let dir = Dir::new();
    let gate = Arc::new((Mutex::new(false), Condvar::new()));
    let entered = Arc::new(AtomicBool::new(false));
    let released = Arc::new(AtomicBool::new(false));
    let after = Arc::new(AtomicUsize::new(0));
    let sink: dream_command_lib::supervisor::backend::BackendSink = {
        let (gate, entered, released, after) = (gate.clone(), entered.clone(), released.clone(), after.clone());
        Arc::new(move |_event: BackendEvent| {
            if released.load(Ordering::SeqCst) {
                after.fetch_add(1, Ordering::SeqCst);
            } else if !entered.swap(true, Ordering::SeqCst) {
                let (open, changed) = &*gate;
                let until = Instant::now() + Duration::from_secs(30);
                let mut open = open.lock().unwrap();
                while !*open && !until.saturating_duration_since(Instant::now()).is_zero() {
                    open = changed.wait_timeout(open, until.saturating_duration_since(Instant::now())).unwrap().0;
                }
            }
        })
    };
    let factory = ClaudeFactory::new(ClaudeOptions { program: fake_claude(), ..ClaudeOptions::default() });
    let spec = StartSpec { session_id: "d7".to_string(), backend: "claude".to_string(), cwd: dir.text(), resume: false, had_messages: false, agent_id: None, model: None };
    let backend = factory.start(&spec, sink).unwrap();
    send_within(&backend, "stream-forever").unwrap();
    wait_until("the first words to reach the sink", WAIT, || entered.load(Ordering::SeqCst));
    std::thread::sleep(Duration::from_millis(300));
    backend.stop();
    released.store(true, Ordering::SeqCst);
    {
        let (open, changed) = &*gate;
        *open.lock().unwrap() = true;
        changed.notify_all();
    }
    std::thread::sleep(Duration::from_millis(800));
    assert_eq!(after.load(Ordering::SeqCst), 0, "what the process had said while the backend was stopped was handed on afterwards");
}

#[test]
fn requests_a_turn_ended_without_are_not_left_to_block_the_next_one() {
    let asking = ClaudeOptions { program: fake_claude(), approvals: Approvals::AskHost, ..ClaudeOptions::default() };
    let (backend, events, _dir) = direct_backend_with(asking, "d8", false);
    send_within(&backend, "ask-abort").unwrap();
    wait_until("the request and the turn's end", WAIT, || requests_so_far(&events).len() == 1 && turns_ended(&events) == 1);
    // the turn ended with the request unanswered and not withdrawn: the next turn's request is the one to be put to the owner
    send_within(&backend, "ask Bash").unwrap();
    wait_until("the next turn's request", WAIT, || requests_so_far(&events).len() == 2);
    assert!(backend.answer_approval("fake-req-1", true).is_err(), "the request of the turn that ended is not waiting");
    backend.answer_approval("fake-req-2", true).unwrap();
    wait_until("the second turn to end", WAIT, || turns_ended(&events) == 2);
    backend.stop();
}

#[test]
fn a_request_the_cli_withdrew_is_reported_withdrawn_and_an_answer_after_it_is_an_error_even_before_the_turn_ends() {
    let asking = ClaudeOptions { program: fake_claude(), approvals: Approvals::AskHost, ..ClaudeOptions::default() };
    let (backend, events, _dir) = direct_backend_with(asking, "d9", false);
    send_within(&backend, "ask-cancel").unwrap();
    wait_until("the request", WAIT, || requests_so_far(&events).len() == 1);
    backend.interrupt().unwrap();
    std::thread::sleep(Duration::from_millis(800)); // the CLI has withdrawn the request, and ends the turn three seconds after the interrupt
    assert_eq!(turns_ended(&events), 0, "the test needs the turn to be still open");
    // the withdrawal is said to the log, which then refuses an answer; one that was recorded just before it is told here that
    // nothing was allowed or refused: an error, and not a success that did nothing
    assert!(events.lock().unwrap().iter().any(|e| matches!(e, BackendEvent::ApprovalWithdrawn { request_id } if request_id == "fake-req-1")), "the withdrawal was not reported");
    let err = backend.answer_approval("fake-req-1", true).unwrap_err();
    assert!(err.contains("withdrawn") && err.contains("fake-req-1"), "{err}");
    let again = backend.answer_approval("fake-req-1", true).unwrap_err();
    assert!(again.contains("fake-req-1"), "{again}");
    wait_until("the aborted turn to end", WAIT, || turns_ended(&events) == 1);
    backend.stop();
}

#[test]
fn words_held_when_a_line_over_the_limit_fails_the_session_are_said_before_the_failure() {
    let rig = Rig::fake();
    rig.start("s1");
    let turn = rig.turn("s1", "two-then-huge");
    assert_eq!(words(&turn), "one two ", "{:?}", types(&turn));
    assert_eq!(types(&turn).last().map(String::as_str), Some("backend_failed"));
}

#[test]
fn an_answer_to_a_request_the_cli_withdrew_is_refused_and_does_not_fail_the_session() {
    // the owner interrupts, the CLI withdraws the request and ends the turn three seconds later, and the owner answers the
    // request that is still on their screen: through the supervisor, whose log now says the request was withdrawn
    let rig = Rig::fake_asking();
    rig.start("s1");
    rig.ok(json!({"type": "send_message", "session_id": "s1", "from": "owner", "text": "ask-cancel"}));
    rig.wait_log_20("s1", "the request", |l| count(l, "approval_requested") == 1);
    rig.ok(json!({"type": "interrupt", "session_id": "s1"}));
    std::thread::sleep(Duration::from_millis(800));
    assert_eq!(count(&rig.log("s1"), "turn_ended"), 0, "the test needs the turn to be still open");
    rig.wait_log_20("s1", "the withdrawal to be recorded", |l| count(l, "approval_withdrawn") == 1);
    assert_eq!(rig.refused(json!({"type": "answer_approval", "session_id": "s1", "request_id": "fake-req-1", "allow": true})).0, RejectCode::WrongState);
    let log = rig.wait_log_20("s1", "the aborted turn to end", |l| count(l, "turn_ended") + count(l, "backend_failed") >= 1);
    assert_eq!(count(&log, "backend_failed"), 0, "the answer failed the session: {:?}", types(&log));
    assert_eq!(count(&log, "approval_answered"), 0, "the log shows an allow that did not happen: {:?}", types(&log));
    assert_eq!(rig.state("s1"), Some(SessionState::Idle));
    assert_eq!(rig.said("s1", "say after"), "after ");
}

#[test]
fn a_coloured_stderr_keeps_its_last_line_in_the_reason() {
    // every escape sequence becomes replacement characters of three bytes each: the cut must come after that, from the front
    let rig = Rig::fake();
    rig.start("s1");
    let turn = rig.turn("s1", "coloured-crash");
    let reason = reason_of(&turn);
    assert!(reason.contains("FINAL-LINE: the reason the CLI died"), "the end of stderr was cut away: {} bytes, ending {:?}", reason.len(), &reason[reason.len().saturating_sub(80)..]);
    assert!(!reason.contains('\u{1b}') && !reason.contains("[cut]"), "{} bytes", reason.len());
    assert!(reason.len() <= 4096, "{}", reason.len());
}

#[test]
fn a_request_the_cli_withdrew_while_the_turn_went_on_does_not_fail_the_session() {
    // not seen from the real CLI (it withdrew only to end the turn): the words that follow tell the log the request is moot
    let rig = Rig::fake_asking();
    rig.start("s1");
    rig.ok(json!({"type": "send_message", "session_id": "s1", "from": "owner", "text": "ask-withdraw-continue"}));
    let log = rig.wait_log_20("s1", "the turn to end", |l| count(l, "turn_ended") + count(l, "backend_failed") >= 1);
    assert_eq!(count(&log, "backend_failed"), 0, "the log refused the words that followed the withdrawn request: {:?}", types(&log));
    assert_eq!(words(&log), "carried on");
    assert_eq!(rig.state("s1"), Some(SessionState::Idle));
    assert_eq!(rig.said("s1", "say after"), "after ");
}

#[test]
fn a_bounded_call_that_panics_is_reported_as_a_panic_and_one_that_never_returns_as_a_timeout() {
    let message = |result: Result<(), Box<dyn std::any::Any + Send>>| {
        let e = result.expect_err("the call should have failed the test");
        e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default()
    };
    let panicked = message(std::panic::catch_unwind(|| {
        within(&in_thread(|| -> u32 { panic!("the call's own failure") }), Duration::from_secs(5), "a call");
    }));
    assert!(panicked.contains("ended without a result") && !panicked.contains("did not finish within"), "{panicked}");
    let (hold, held) = std::sync::mpsc::channel::<()>();
    let timed_out = message(std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        within(&in_thread(move || held.recv().unwrap()), Duration::from_millis(200), "a call that waits");
    })));
    assert!(timed_out.contains("did not finish within") && timed_out.contains("a call that waits"), "{timed_out}");
    drop(hold);
}

#[test]
fn words_after_a_request_withdraw_it_in_the_backend_as_in_the_log_and_the_next_request_is_put_forward() {
    // request 1, words with no withdrawal line, request 2: the log reads the words as a withdrawal of request 1, so the
    // backend must put request 2 to the owner and not hold it behind request 1 for ever
    let rig = Rig::fake_asking();
    rig.start("s1");
    rig.ok(json!({"type": "send_message", "session_id": "s1", "from": "owner", "text": "ask-text-ask"}));
    let log = rig.wait_log_20("s1", "the second request", |l| count(l, "approval_requested") == 2 || count(l, "backend_failed") == 1);
    assert_eq!(count(&log, "backend_failed"), 0, "{:?}", types(&log));
    assert_eq!(types(&log)[1..], ["message_sent", "approval_requested", "agent_text", "approval_requested"]);
    assert_eq!(rig.state("s1"), Some(SessionState::WaitingApproval));
    // only the second can be answered: the first was withdrawn
    assert_eq!(rig.refused(json!({"type": "answer_approval", "session_id": "s1", "request_id": "fake-req-1", "allow": true})).0, RejectCode::WrongState);
    rig.ok(json!({"type": "answer_approval", "session_id": "s1", "request_id": "fake-req-2", "allow": true}));
    let log = rig.wait_log_20("s1", "the turn to end", |l| count(l, "turn_ended") == 1);
    assert_eq!(words(&log), "moved on second answered");
}

#[test]
fn a_tool_request_that_names_no_tool_is_refused_by_name_and_not_waited_on() {
    let rig = Rig::fake_asking();
    rig.start("s1");
    let turn = rig.turn("s1", "bad-no-tool");
    assert_eq!(words(&turn), "refused:error", "{:?}", types(&turn));
    assert_eq!(count(&turn, "approval_requested"), 0, "a request with no tool is not put to the owner");
    assert!(matches!(turn.last().unwrap().kind, EventKind::TurnEnded { ok: true, .. }));
}

#[test]
fn a_request_with_no_id_cannot_be_answered_and_fails_the_session_and_is_not_dropped() {
    let rig = Rig::fake_asking();
    rig.start("s1");
    let pid = pid_in(&rig.said("s1", "pid"), "pid=");
    let turn = rig.turn("s1", "bad-no-id");
    let reason = reason_of(&turn);
    assert!(reason.contains("cannot answer") && reason.contains("no id"), "{reason}");
    assert_eq!(rig.state("s1"), Some(SessionState::Suspended));
    // the process that waits for an answer nothing can give is ended, and not left to wait
    wait_gone(pid);
}

#[test]
fn a_secret_the_cli_echoes_when_it_dies_is_masked_in_the_log() {
    let rig = Rig::fake();
    rig.start("s1");
    let turn = rig.turn("s1", "secret-crash");
    let reason = reason_of(&turn);
    assert!(reason.contains("FINAL-LINE: the reason the CLI died"), "{reason}");
    assert!(reason.contains("ANTHROPIC_API_KEY=[redacted]") && reason.contains("Bearer [redacted]"), "{reason}");
    for secret in ["sk-ant-api03-ABCDEFGHIJKLMNOP1234", "abc.def.ghi-secret-bearer"] {
        assert!(!reason.contains(secret), "the log holds {secret}");
    }
}

#[test]
fn a_key_that_straddles_the_cut_of_the_end_of_stderr_is_masked_whole_and_not_left_in_part() {
    // the key begins 3540 bytes from the end of stderr and the reason keeps the last 3500: cut first, 56 of its characters would
    // be left without the prefix that says what it is
    let rig = Rig::fake();
    rig.start("s1");
    let turn = rig.turn("s1", "key-at-the-cut");
    let reason = reason_of(&turn);
    assert!(reason.contains("[redacted]"), "the key was not masked: {} bytes", reason.len());
    assert!(!reason.contains(&"A".repeat(20)), "part of the key is in the log");
    assert!(reason.contains(&"f".repeat(3000)), "and the end of stderr is still there");
}

#[test]
fn what_is_shown_does_not_begin_with_part_of_a_word_the_cut_fell_inside() {
    // the whole of stderr is held, and the cut to what is shown falls inside a word of 3700 characters: the part of it that is
    // left is not shown, since at a cut it can be the end of something the masking could not see
    let rig = Rig::fake();
    rig.start("s1");
    let turn = rig.turn("s1", "word-at-the-cut");
    let reason = reason_of(&turn);
    assert!(!reason.contains(&"b".repeat(20)), "the reason begins inside the long word: {} bytes", reason.len());
    assert!(reason.contains("END"), "{reason}");
}

#[test]
fn the_end_of_a_key_at_the_oldest_edge_of_the_held_stderr_is_not_shown() {
    // the held window begins 29 bytes into a key, and colour codes after it shrink the text below what is shown: the 67 characters
    // left are no prefix any match can see, so the first partial word of text that begins at a cut is not shown
    let rig = Rig::fake();
    rig.start("s1");
    let turn = rig.turn("s1", "key-at-the-window-start");
    let reason = reason_of(&turn);
    assert!(!reason.contains(&"A".repeat(20)), "the end of the key is in the log: {reason}");
    assert!(reason.contains("END"), "{reason}");
}

#[test]
fn a_session_in_a_folder_the_owner_did_not_trust_is_not_given_that_folder_s_settings() {
    // the owner's decision of 2026-11-24 (work order 96738fbb): the list of trusted folders starts empty, and a session in a
    // folder not on it reads the owner's own settings and not the folder's (the hooks, allow rules, `apiKeyHelper`, environment
    // and MCP servers a folder can hold). The real CLI's reading of them is held by `claude_real.rs`.
    let rig = Rig::fake();
    rig.start("s1");
    let said = rig.said("s1", "args");
    assert!(said.contains("--setting-sources user "), "{said}");
    assert!(!said.contains("project") && !said.contains("local"), "the folder's own settings are read: {said}");
    let isolated = Rig::with(ClaudeOptions { program: fake_claude(), settings: dream_command_lib::supervisor::claude::Settings::Isolated, ..ClaudeOptions::default() });
    isolated.start("s1");
    let said = isolated.said("s1", "args");
    assert!(said.contains("--setting-sources  --strict-mcp-config"), "isolated reads no settings in a folder that is not trusted: {said}");
}

#[test]
fn a_session_in_a_folder_the_owner_trusts_is_given_that_folder_s_settings_too() {
    let rig = Rig::with_trusted_work(ClaudeOptions { program: fake_claude(), ..ClaudeOptions::default() });
    rig.start("s1");
    let said = rig.said("s1", "args");
    assert!(said.contains("--setting-sources user,project,local "), "{said}");
}

#[test]
fn a_request_that_waited_behind_a_withdrawn_one_is_put_to_the_owner_without_waiting_for_the_turn_to_end() {
    // two requests, the first is put to the owner; the CLI withdraws it on an interrupt and goes on waiting for the second:
    // nothing else would put the second forward (work order 06d07c60 recorded this as a limit; the withdrawal is reported now
    // and the next request follows it)
    let rig = Rig::fake_asking();
    rig.start("s1");
    rig.ok(json!({"type": "send_message", "session_id": "s1", "from": "owner", "text": "ask2-cancel-first"}));
    rig.wait_log_20("s1", "the first request", |l| count(l, "approval_requested") == 1);
    rig.ok(json!({"type": "interrupt", "session_id": "s1"}));
    let log = rig.wait_log_20("s1", "the second request to be put to the owner", |l| count(l, "approval_requested") == 2);
    let order = types(&log);
    let withdrawn = order.iter().position(|t| t == "approval_withdrawn").expect("the withdrawal was not recorded");
    let second = order.iter().rposition(|t| t == "approval_requested").unwrap();
    assert!(withdrawn < second, "{order:?}");
    assert_eq!(rig.refused(json!({"type": "answer_approval", "session_id": "s1", "request_id": "fake-req-1", "allow": true})).0, RejectCode::WrongState);
    rig.ok(json!({"type": "answer_approval", "session_id": "s1", "request_id": "fake-req-2", "allow": true}));
    let log = rig.wait_log_20("s1", "the turn to end", |l| count(l, "turn_ended") == 1);
    assert!(words(&log).contains("fake-req-2=echo fake-req-2"), "{:?}", words(&log));
    assert_eq!(count(&log, "backend_failed"), 0, "{:?}", types(&log));
}

/// The environment every start of the stand-in had (a new process, the question whether a session can be resumed, a resumed process), as the stand-in logged it:
/// the CLAUDE and ANTHROPIC variables with their values, PATH, and every variable there was, joined by `|`.
fn start_environments_in(folder: &std::path::Path) -> Vec<String> {
    std::fs::read_to_string(folder.join(".fake-claude").join("starts-env.log")).unwrap_or_default().lines().map(str::to_string).collect()
}

/// Every start of the stand-in in the session's folder, one line of arguments each (the stand-in writes them).
fn starts_in(folder: &std::path::Path) -> Vec<String> {
    std::fs::read_to_string(folder.join(".fake-claude").join("starts.log")).unwrap_or_default().lines().map(str::to_string).collect()
}

#[test]
fn the_question_whether_a_session_can_be_resumed_and_the_resumed_session_read_the_same_settings_as_a_new_one() {
    // the question is a start of the CLI too, with the folder's hooks and servers if it were let read them (ADR 0018): a folder
    // that is not trusted is not read by the question, by the session that goes on, or by the one that began
    for (trusted, sources) in [(false, "user"), (true, "user,project,local")] {
        let options = ClaudeOptions { program: fake_claude(), ..ClaudeOptions::default() };
        let rig = if trusted { Rig::with_trusted_work(options) } else { Rig::with(options) };
        rig.start("had");
        rig.said("had", "args");
        rig.ok(json!({"type": "suspend", "session_id": "had"}));
        rig.ok(json!({"type": "resume", "session_id": "had"}));
        rig.said("had", "args");
        let starts = starts_in(&rig.work);
        let resumes = starts.iter().filter(|l| l.contains("--resume ")).count();
        assert!(resumes >= 2, "the question and the resumed process are both starts: {starts:?}");
        assert!(starts.len() >= 3, "{starts:?}");
        // each start is given the flag once, with this value and no other (the CLI takes the last of two, so a second flag
        // appended after the arguments would be the one that counts)
        for line in &starts {
            let words: Vec<&str> = line.split(' ').collect();
            // the CLI also takes `--setting-sources=<sources>`, and the later of two wins: any word that begins with the flag counts
            let at: Vec<usize> = words.iter().enumerate().filter(|(_, w)| w.starts_with("--setting-sources")).map(|(i, _)| i).collect();
            assert_eq!(at.len(), 1, "trusted {trusted}: a start was given the flag {} times: {line}", at.len());
            assert_eq!(words[at[0]], "--setting-sources", "trusted {trusted}: the flag was given in another form: {line}");
            assert_eq!(words.get(at[0] + 1), Some(&sources), "trusted {trusted}: a start was given other sources than {sources:?}: {line}");
        }
    }
}

#[test]
fn the_reason_keeps_the_last_3500_bytes_of_stderr_and_not_more_or_less() {
    // stderr is 900 words of 6 bytes, `w0001 ` to `w0900 `: 5,400 bytes. The last 3,500 begin inside word 317 (byte 1,900), whose
    // first part is not shown (a cut inside a word does not show the part of it), so the reason begins at `w0318` at the least
    // and holds `w0320`; a longer tail would hold `w0310`, a shorter one would not hold `w0320`
    let rig = Rig::fake();
    rig.start("s1");
    let turn = rig.turn("s1", "numbered-stderr");
    let reason = reason_of(&turn);
    assert!(reason.contains("w0900"), "the end of stderr is not in the reason: {reason}");
    assert!(reason.contains("w0320"), "the reason keeps less than the last 3500 bytes: {} bytes", reason.len());
    assert!(!reason.contains("w0310"), "the reason keeps more than the last 3500 bytes: {} bytes", reason.len());
}

#[test]
fn what_the_owner_configured_arrives_whole_and_not_only_by_name() {
    // every value reaches the process as it was: a login, a folder, a key and a base URL
    let values = [("CLAUDE_CODE_OAUTH_TOKEN", "owner-login"), ("CLAUDE_CONFIG_DIR", "C:/owner/config"), ("ANTHROPIC_API_KEY", "owner-key"), ("ANTHROPIC_BASE_URL", "https://example.test/v1")];
    for (name, value) in values {
        let said = started_with_only(&values, |rig| rig.said("s1", &format!("envvalue {name}")));
        assert_eq!(said, format!("{name}={value}"), "{name}");
    }
    // and a host marker is not set at all
    let said = started_with_only(&[("CLAUDE_CODE_HOST_HONORS_DEFAULT_TO_NO_IN_DIFF", "1")], |rig| rig.said("s1", "envvalue CLAUDE_CODE_HOST_HONORS_DEFAULT_TO_NO_IN_DIFF"));
    assert_eq!(said, "CLAUDE_CODE_HOST_HONORS_DEFAULT_TO_NO_IN_DIFF is not set");
}

#[test]
fn a_resumed_session_and_the_probe_for_it_get_the_same_environment_as_a_new_one() {
    // the markers of a host are in the app's environment when the session is resumed (and when the question whether it can be resumed is asked)
    let owner = [("CLAUDE_CODE_OAUTH_TOKEN", "owner-login"), ("CLAUDE_CONFIG_DIR", "C:/owner/config"), ("ANTHROPIC_API_KEY", "owner-key"), ("ANTHROPIC_BASE_URL", "https://example.test/v1"), ("ANTHROPIC_CUSTOM_HEADERS", "  padded  "), ("ANTHROPIC_AUTH_TOKEN", "owner-token"), ("CLAUDE_CODE_USE_BEDROCK", "1"), ("CLAUDE_CODE_GIT_BASH_PATH", "C:/owner/bash.exe")];
    let host = [("CLAUDECODE", "1"), ("CLAUDE_CODE_SESSION_ID", "x"), ("CLAUDE_CODE_HOST_HONORS_DEFAULT_TO_NO_IN_DIFF", "1"), ("CLAUDE_CODE_STARTER_READS_FOLDER_SETTINGS", "1")];
    let all: Vec<(&str, &str)> = owner.iter().chain(host.iter()).copied().collect();
    let mut starts = Vec::new();
    let mut everything = String::new();
    let said = with_environment(&all, |rig| {
        // what a start should have: the whole environment of the app (as it is now, the test's variables in it) except the markers of the host
        let mut left: Vec<(String, String)> = std::env::vars_os()
            .map(|(k, v)| (k.to_string_lossy().to_string(), v.to_string_lossy().to_string()))
            .filter(|(k, _)| !host.iter().any(|(marker, _)| marker == k))
            .collect();
        left.sort();
        everything = format!("{left:?}");
        rig.start("s1");
        // a turn, so that there is a conversation to resume
        assert_eq!(rig.said("s1", "say before"), "before ");
        rig.ok(json!({"type": "suspend", "session_id": "s1"}));
        rig.ok(json!({"type": "resume", "session_id": "s1"}));
        let names = rig.said("s1", "env");
        let value = rig.said("s1", "envvalue CLAUDE_CODE_OAUTH_TOKEN");
        starts = start_environments_in(&rig.work);
        format!("{names}|{value}")
    });
    // the new process, the question whether the session can be resumed, and the resumed process: three starts, none with a marker
    // and each with every value as the owner set it, and with all the rest of the app's environment (HOME, SystemRoot, a proxy setting) as it was
    let path = std::env::var_os("PATH").map(|v| v.to_string_lossy().to_string()).unwrap_or_default();
    let whole = format!("ANTHROPIC_API_KEY=owner-key|ANTHROPIC_AUTH_TOKEN=owner-token|ANTHROPIC_BASE_URL=https://example.test/v1|ANTHROPIC_CUSTOM_HEADERS=  padded  |CLAUDE_CODE_GIT_BASH_PATH=C:/owner/bash.exe|CLAUDE_CODE_OAUTH_TOKEN=owner-login|CLAUDE_CODE_USE_BEDROCK=1|CLAUDE_CONFIG_DIR=C:/owner/config|PATH={path}|ALL={everything}");
    assert_eq!(starts, vec![whole; 3], "every start of the session, the probe among them");
    assert_eq!(said, "env:CLAUDE_CODE_GIT_BASH_PATH,CLAUDE_CODE_OAUTH_TOKEN,CLAUDE_CODE_USE_BEDROCK,CLAUDE_CONFIG_DIR|CLAUDE_CODE_OAUTH_TOKEN=owner-login", "the resumed process has the owner's configuration, whole, and no marker of a host");
}

#[test]
fn a_test_that_fails_inside_the_environment_helper_leaves_the_app_s_environment_as_it_was() {
    // the helper takes the app's own CLAUDE variables away and sets the test's: a panic in between must put back the one and remove the other
    let _alone = CLAUDE_ENVIRONMENT.lock().unwrap_or_else(|e| e.into_inner());
    std::env::set_var("CLAUDE_VARIABLE_OF_THE_APP", "the app's own");
    // while a test runs inside the helper the app's own variable is not there
    let inside = with_environment_held(&[], |_| std::env::var_os("CLAUDE_VARIABLE_OF_THE_APP").is_some().to_string());
    assert_eq!(inside, "false", "the helper takes the app's own CLAUDE variables away while the test runs");
    let failed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        with_environment_held(&[("CLAUDE_VARIABLE_OF_THE_TEST", "x")], |_| panic!("a test that fails"));
    }));
    assert!(failed.is_err());
    let (app, test) = (std::env::var("CLAUDE_VARIABLE_OF_THE_APP"), std::env::var_os("CLAUDE_VARIABLE_OF_THE_TEST"));
    std::env::remove_var("CLAUDE_VARIABLE_OF_THE_APP");
    assert_eq!(app.as_deref(), Ok("the app's own"), "the app's variable is put back");
    assert!(test.is_none(), "the test's variable is taken away");
}

#[test]
fn a_value_that_is_not_text_reaches_the_process_whole() {
    #[cfg(windows)]
    let weird = {
        use std::os::windows::ffi::OsStringExt;
        std::ffi::OsString::from_wide(&[0x0041, 0xD800, 0x0042])
    };
    #[cfg(not(windows))]
    let weird = {
        use std::os::unix::ffi::OsStringExt;
        std::ffi::OsString::from_vec(vec![0x41, 0xFF, 0x42])
    };
    let said = with_environment(&[("CLAUDE_CONFIG_DIR", "removed below by the guard")], |rig| {
        // the helper took the app's variables away and set the test's: make the value one that is not text before the session starts
        std::env::set_var("CLAUDE_CONFIG_DIR", &weird);
        rig.start("s1");
        rig.said("s1", "envraw CLAUDE_CONFIG_DIR")
    });
    assert_eq!(said, format!("CLAUDE_CONFIG_DIR={weird:?}"), "the owner's configuration folder arrives as it was, also when it is not text");
}

/// None of the CLIs the factories above refused to start was started after all. The stand-in writes its log once it runs, which is a
/// little after a spawn, so look after a pause and not at once: a check made at once passed on about half the runs when the factory
/// started the CLI and refused afterwards.
fn never_started(dirs: &[(String, Dir)]) {
    std::thread::sleep(Duration::from_millis(1500));
    for (label, dir) in dirs {
        assert!(!dir.path().join(".fake-claude").join("starts.log").exists(), "{label}: the CLI was started");
    }
}

#[test]
fn a_session_of_an_agent_is_not_started_or_resumed_by_a_factory_that_cannot_read_instructions() {
    let mut dirs = Vec::new();
    for (resume, model) in [(false, None), (true, None), (false, Some("haiku")), (true, Some("haiku"))] {
        let dir = Dir::new();
        let sink: dream_command_lib::supervisor::backend::BackendSink = Arc::new(|_| {});
        let options = ClaudeOptions { program: fake_claude(), ..ClaudeOptions::default() };
        let spec = StartSpec { session_id: "a1".to_string(), backend: "claude".to_string(), cwd: dir.text(), resume, had_messages: resume, agent_id: Some("an-agent".to_string()), model: model.map(str::to_string) };
        let refused = match ClaudeFactory::new(options).start(&spec, sink) {
            Ok(backend) => {
                backend.stop();
                panic!("resume={resume} model={model:?}: an agent's session was started by a factory that could not tell it what its owner wrote");
            }
            Err(why) => why,
        };
        assert!(refused.contains("no way to read the instructions of an agent") && refused.contains("so the agent was not started without them"), "resume={resume} model={model:?}: {refused}");
        dirs.push((format!("resume={resume} model={model:?}"), dir));
    }
    never_started(&dirs);
}

#[test]
fn the_instructions_a_factory_was_built_with_are_given_to_no_session_whose_agent_has_none() {
    for agent in [Some("an-agent"), None] {
        let dir = Dir::new();
        let sink: dream_command_lib::supervisor::backend::BackendSink = Arc::new(|_| {});
        let options = ClaudeOptions { program: fake_claude(), instructions: Some("the factory's own text".to_string()), ..ClaudeOptions::default() };
        let reader: dream_command_lib::supervisor::claude::InstructionsOf = Arc::new(|_: &str| Ok(None));
        let spec = StartSpec { session_id: "f1".to_string(), backend: "claude".to_string(), cwd: dir.text(), resume: false, had_messages: false, agent_id: agent.map(str::to_string), model: None };
        let backend = ClaudeFactory::new(options).with_instructions(reader).start(&spec, sink).unwrap_or_else(|e| panic!("did not start: {e}"));
        let path = dir.path().join(".fake-claude").join("starts-argv.log");
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        let started: Vec<String> = loop {
            let starts: Vec<Vec<String>> = std::fs::read_to_string(&path).unwrap_or_default().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
            if let Some(first) = starts.into_iter().next() {
                break first;
            }
            assert!(std::time::Instant::now() < deadline, "the stand-in never wrote down its arguments");
            std::thread::sleep(Duration::from_millis(20));
        };
        backend.stop();
        assert!(!started.iter().any(|a| a.starts_with("--append-system-prompt")), "agent={agent:?}: the factory's own text was given: {started:?}");
    }
}

#[test]
fn an_agents_session_resumed_with_no_history_is_started_as_a_new_one_with_its_instructions() {
    let dir = Dir::new();
    let sink: dream_command_lib::supervisor::backend::BackendSink = Arc::new(|_| {});
    let options = ClaudeOptions { program: fake_claude(), ..ClaudeOptions::default() };
    let reader: dream_command_lib::supervisor::claude::InstructionsOf = Arc::new(|_: &str| Ok(Some("never touch the tests".to_string())));
    let spec = StartSpec { session_id: "n1".to_string(), backend: "claude".to_string(), cwd: dir.text(), resume: true, had_messages: false, agent_id: Some("an-agent".to_string()), model: None };
    let backend = ClaudeFactory::new(options).with_instructions(reader).start(&spec, sink).unwrap_or_else(|e| panic!("did not start: {e}"));
    // the stand-in writes each start's arguments as a list once it runs: the question whether the conversation exists, then the new session
    let path = dir.path().join(".fake-claude").join("starts-argv.log");
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    let starts: Vec<Vec<String>> = loop {
        let starts: Vec<Vec<String>> = std::fs::read_to_string(&path).unwrap_or_default().lines().map(|l| serde_json::from_str(l).unwrap()).collect();
        if starts.len() >= 2 {
            break starts;
        }
        assert!(std::time::Instant::now() < deadline, "the stand-in never wrote down two starts: {starts:?}");
        std::thread::sleep(Duration::from_millis(20));
    };
    backend.stop();
    assert!(starts[0].iter().any(|a| a == "--resume"), "the first start asks whether the conversation exists: {:?}", starts[0]);
    let started = &starts[1];
    assert!(started.iter().any(|a| a == "--session-id") && !started.iter().any(|a| a == "--resume"), "{started:?}");
    assert!(started.iter().any(|a| a == "--append-system-prompt=never touch the tests"), "a session with no history is started with its instructions: {started:?}");
    assert!(!started.iter().any(|a| a == "--system-prompt-snapshot"), "a new conversation records the prompt it is given: {started:?}");
}

#[test]
fn an_agents_session_is_refused_with_the_reason_when_its_instructions_cannot_be_read_new_or_resumed() {
    let mut dirs = Vec::new();
    for (resume, had_messages, model) in [(false, false, None), (true, true, None), (true, false, None), (false, false, Some("haiku")), (true, true, Some("haiku")), (true, false, Some("haiku"))] {
        let dir = Dir::new();
        let sink: dream_command_lib::supervisor::backend::BackendSink = Arc::new(|_| {});
        let options = ClaudeOptions { program: fake_claude(), ..ClaudeOptions::default() };
        let spec = StartSpec { session_id: "r1".to_string(), backend: "claude".to_string(), cwd: dir.text(), resume, had_messages, agent_id: Some("an-agent".to_string()), model: model.map(str::to_string) };
        let refused = match ClaudeFactory::new(options).with_instructions(Arc::new(|_: &str| Err("the disk is gone".to_string()))).start(&spec, sink) {
            Ok(backend) => {
                backend.stop();
                panic!("resume={resume} history={had_messages} model={model:?}: an agent's session was started though its instructions could not be read");
            }
            Err(why) => why,
        };
        assert!(refused.contains("could not be read") && refused.contains("the disk is gone") && refused.contains("so it was not started without them"), "resume={resume} history={had_messages} model={model:?}: {refused}");
        dirs.push((format!("resume={resume} history={had_messages} model={model:?}"), dir));
    }
    never_started(&dirs);
}

#[test]
fn a_session_started_on_a_model_runs_the_cli_on_it_before_the_factorys_own() {
    let start_with = |factory_model: Option<&str>, session_model: Option<&str>| -> String {
        let dir = Dir::new();
        let events: Events = Arc::new(Mutex::new(Vec::new()));
        let sink_events = events.clone();
        let sink: dream_command_lib::supervisor::backend::BackendSink = Arc::new(move |e| sink_events.lock().unwrap().push(e));
        let options = ClaudeOptions { program: fake_claude(), model: factory_model.map(str::to_string), ..ClaudeOptions::default() };
        let spec = StartSpec { session_id: "m1".to_string(), backend: "claude".to_string(), cwd: dir.text(), resume: false, had_messages: false, agent_id: None, model: session_model.map(str::to_string) };
        let backend = ClaudeFactory::new(options).start(&spec, sink).unwrap_or_else(|e| panic!("did not start: {e}"));
        // the stand-in writes its arguments down once it is running, which is after the start has returned
        let path = dir.path().join(".fake-claude").join("starts.log");
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        let log = loop {
            match std::fs::read_to_string(&path) {
                Ok(text) if !text.is_empty() => break text,
                _ => {
                    assert!(std::time::Instant::now() < deadline, "the stand-in never wrote down its arguments");
                    std::thread::sleep(Duration::from_millis(20));
                }
            }
        };
        backend.stop();
        log.lines().last().unwrap().to_string()
    };
    let model_of = |line: &str| line.split(' ').collect::<Vec<_>>().windows(2).find(|w| w[0] == "--model").map(|w| w[1].to_string());
    assert_eq!(model_of(&start_with(None, Some("claude-opus-5-5"))), Some("claude-opus-5-5".to_string()), "the session's model");
    assert_eq!(model_of(&start_with(Some("claude-haiku-5-5"), Some("claude-opus-5-5"))), Some("claude-opus-5-5".to_string()), "the session's model wins over the factory's");
    assert_eq!(model_of(&start_with(Some("claude-haiku-5-5"), None)), Some("claude-haiku-5-5".to_string()), "a session that names none runs on the factory's");
    assert_eq!(model_of(&start_with(None, None)), None, "neither: the CLI is given no --model and chooses its own");
    // a name with every kind of mark in it, and the longest, reaches the argument as it is: not cut, not folded to lower case, not cleaned
    for model in punctuated_models() {
        assert_eq!(model_of(&start_with(None, Some(&model))), Some(model.clone()), "{model}");
    }
}

/// Names a model may have that are not plain: marks, capitals and the longest length.
fn punctuated_models() -> Vec<String> {
    vec!["claude-sonnet-5-5[1m]".to_string(), "a.b_c:d[1m]/x".to_string(), "Claude-Opus-5-5".to_string(), format!("{}abcdefgh", "a.b_c:d[1m]/".repeat(10))]
}

#[test]
fn a_session_started_on_a_model_is_resumed_on_the_same_model() {
    let model_of = |args: &str| args.split(' ').collect::<Vec<_>>().windows(2).find(|w| w[0] == "--model").map(|w| w[1].to_string());
    let rig = Rig::fake();
    rig.ok(json!({"type": "start_session", "session_id": "m1", "backend": "claude", "cwd": rig.work_text(), "model": "claude-opus-5-5"}));
    let first = rig.said("m1", "args");
    assert!(first.contains("--session-id "), "{first}");
    assert_eq!(model_of(&first).as_deref(), Some("claude-opus-5-5"), "{first}");
    // a turn has been had, so the session has a conversation to resume, and the resume is of that conversation, on the same model
    rig.ok(json!({"type": "suspend", "session_id": "m1"}));
    rig.ok(json!({"type": "resume", "session_id": "m1"}));
    let resumed = rig.said("m1", "args");
    assert!(resumed.contains("--resume ") && !resumed.contains("--session-id"), "it was a resume: {resumed}");
    assert_eq!(model_of(&resumed).as_deref(), Some("claude-opus-5-5"), "the resumed CLI runs on the model the session was started with: {resumed}");
    // a name with marks, capitals or the longest length is resumed on exactly that name
    for (i, model) in punctuated_models().into_iter().enumerate() {
        let id = format!("p{i}");
        rig.ok(json!({"type": "start_session", "session_id": id, "backend": "claude", "cwd": rig.work_text(), "model": model}));
        assert_eq!(model_of(&rig.said(&id, "args")), Some(model.clone()), "{model}");
        rig.ok(json!({"type": "suspend", "session_id": id}));
        rig.ok(json!({"type": "resume", "session_id": id}));
        let again = rig.said(&id, "args");
        assert!(again.contains("--resume "), "{again}");
        assert_eq!(model_of(&again), Some(model.clone()), "resumed: {model}");
    }
    // a session that named none is resumed with none
    rig.start("plain");
    assert_eq!(model_of(&rig.said("plain", "args")), None);
    rig.ok(json!({"type": "suspend", "session_id": "plain"}));
    rig.ok(json!({"type": "resume", "session_id": "plain"}));
    assert_eq!(model_of(&rig.said("plain", "args")), None);
}
