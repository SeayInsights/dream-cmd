//! The Claude backend against the installed `claude` CLI (work order 5180c9e9, ADR 0018).
//!
//! Every test here is ignored by default: it starts the real CLI, which needs the owner's sign-in, takes seconds and costs
//! a fraction of a cent a turn (the cheapest model, one-word answers). Run them with
//!
//!     cargo test --test claude_real -- --ignored --test-threads=1
//!
//! They are the proof that the stand-in `claude` of the other tests is not the only thing the backend has met.

mod support;

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use dream_command_lib::supervisor::claude::{Approvals, ClaudeFactory, ClaudeOptions, InstructionsOf, Settings};
use dream_command_lib::supervisor::protocol::{EventKind, SessionState};
use serde_json::json;
use support::{count, types, words, Rig};

/// A turn of the real CLI: seconds, and longer with the owner's hooks.
const TURN: Duration = Duration::from_secs(120);

fn options(approvals: Approvals, settings: Settings) -> ClaudeOptions {
    ClaudeOptions { model: Some("haiku".to_string()), approvals, settings, ..ClaudeOptions::default() }
}

fn rig(approvals: Approvals, settings: Settings) -> Rig {
    let version = std::process::Command::new("claude").arg("--version").output().expect("these tests need the installed `claude` on the PATH");
    assert!(version.status.success(), "`claude --version` failed");
    eprintln!("claude {}", String::from_utf8_lossy(&version.stdout).trim());
    Rig::with(options(approvals, settings))
}

fn turn_end(turn: &[dream_command_lib::supervisor::protocol::Event]) -> &EventKind {
    &turn.iter().rev().find(|e| matches!(e.kind, EventKind::TurnEnded { .. } | EventKind::BackendFailed { .. })).expect("the turn ended").kind
}

#[test]
#[ignore = "starts the real claude CLI"]
fn a_real_turn_streams_its_text_and_ends_and_the_same_process_takes_the_next() {
    let rig = rig(Approvals::Refuse, Settings::Isolated);
    rig.start("real-1");
    let began = Instant::now();
    let turn = rig.turn_within("real-1", "Reply with exactly the one word: OK", TURN);
    println!("MEASURE_ISOLATED {}", began.elapsed().as_millis());
    assert!(words(&turn).contains("OK"), "{:?}", words(&turn));
    assert!(matches!(turn_end(&turn), EventKind::TurnEnded { ok: true, reason: None }), "{:?}", turn_end(&turn));
    assert_eq!(rig.state("real-1"), Some(SessionState::Idle));
    let again = rig.turn_within("real-1", "Reply with exactly the one word: AGAIN", TURN);
    assert!(words(&again).contains("AGAIN"), "{:?}", words(&again));
}

#[test]
#[ignore = "starts the real claude CLI"]
fn a_real_turn_ends_with_the_owner_s_own_settings_and_hooks() {
    let rig = rig(Approvals::Refuse, Settings::Owner);
    rig.start("real-owner");
    let began = Instant::now();
    let turn = rig.turn_within("real-owner", "Reply with exactly the one word: OK", TURN);
    println!("MEASURE_OWNER {}", began.elapsed().as_millis());
    assert!(matches!(turn_end(&turn), EventKind::TurnEnded { ok: true, .. }), "{:?}", turn_end(&turn));
    assert!(words(&turn).contains("OK"), "{:?}", words(&turn));
}

#[test]
#[ignore = "starts the real claude CLI"]
fn a_real_interrupt_aborts_the_turn_and_the_session_takes_another() {
    let rig = rig(Approvals::Refuse, Settings::Isolated);
    rig.start("real-int");
    rig.ok(json!({"type": "send_message", "session_id": "real-int", "from": "owner", "text": "Write every whole number from 1 to 5000, separated by commas, with no other text."}));
    rig.wait_log("real-int", "the first words", TURN, |l| !words(l).is_empty());
    rig.ok(json!({"type": "interrupt", "session_id": "real-int"}));
    let log = rig.wait_log("real-int", "the aborted turn to end", TURN, |l| count(l, "turn_ended") == 1);
    match &log.last().unwrap().kind {
        EventKind::TurnEnded { ok: false, reason: Some(why) } => assert!(why.contains("aborted"), "{why}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(rig.state("real-int"), Some(SessionState::Idle));
    let after = rig.turn_within("real-int", "Reply with exactly the one word: AGAIN", TURN);
    assert!(words(&after).contains("AGAIN"), "{:?}", words(&after));
}

fn bash_turn(rig: &Rig, id: &str, file: &str) {
    let command = format!("node -e \"require('fs').writeFileSync('{file}','ran')\"");
    rig.ok(json!({"type": "send_message", "session_id": id, "from": "owner", "text": format!("Run exactly this bash command, then reply with the one word DONE: {command}")}));
}

#[test]
#[ignore = "starts the real claude CLI"]
fn a_real_tool_asks_and_a_deny_stops_it_and_an_allow_runs_it() {
    let rig = rig(Approvals::AskHost, Settings::Isolated);
    let marker = rig.work.join("ran-denied.txt");
    rig.start("real-deny");
    bash_turn(&rig, "real-deny", &marker.to_string_lossy().replace('\\', "/"));
    let log = rig.wait_log("real-deny", "the request", TURN, |l| count(l, "approval_requested") == 1);
    let request_id = match &log.last().unwrap().kind {
        EventKind::ApprovalRequested { request_id, tool, .. } => {
            assert_eq!(tool, "Bash");
            request_id.clone()
        }
        other => panic!("{other:?}"),
    };
    assert_eq!(rig.state("real-deny"), Some(SessionState::WaitingApproval));
    rig.ok(json!({"type": "answer_approval", "session_id": "real-deny", "request_id": request_id, "allow": false}));
    rig.wait_log("real-deny", "the turn to end", TURN, |l| count(l, "turn_ended") == 1);
    assert!(!marker.exists(), "a tool the owner refused ran");

    let marker = rig.work.join("ran-allowed.txt");
    rig.start("real-allow");
    bash_turn(&rig, "real-allow", &marker.to_string_lossy().replace('\\', "/"));
    let log = rig.wait_log("real-allow", "the request", TURN, |l| count(l, "approval_requested") == 1);
    let request_id = match &log.last().unwrap().kind {
        EventKind::ApprovalRequested { request_id, .. } => request_id.clone(),
        other => panic!("{other:?}"),
    };
    rig.ok(json!({"type": "answer_approval", "session_id": "real-allow", "request_id": request_id, "allow": true}));
    rig.wait_log("real-allow", "the turn to end", TURN, |l| count(l, "turn_ended") == 1);
    assert!(marker.exists(), "a tool the owner allowed did not run");
}

#[test]
#[ignore = "starts the real claude CLI"]
fn a_real_session_with_nobody_to_ask_refuses_a_tool_for_itself_and_asks_nobody() {
    let rig = rig(Approvals::Refuse, Settings::Isolated);
    let marker = rig.work.join("ran-refused.txt");
    rig.start("real-none");
    bash_turn(&rig, "real-none", &marker.to_string_lossy().replace('\\', "/"));
    let log = rig.wait_log("real-none", "the turn to end", TURN, |l| count(l, "turn_ended") == 1);
    assert_eq!(count(&log, "approval_requested"), 0, "{:?}", types(&log));
    assert!(!marker.exists(), "a tool nobody was asked about ran");
    assert!(matches!(&log.last().unwrap().kind, EventKind::TurnEnded { ok: true, .. }), "the turn ends normally: {:?}", log.last().unwrap().kind);
}

#[test]
#[ignore = "starts the real claude CLI"]
fn a_real_session_is_resumed_with_its_history_and_one_with_no_history_is_started_again() {
    let rig = rig(Approvals::Refuse, Settings::Isolated);
    rig.start("real-had");
    rig.turn_within("real-had", "Remember this word: PELICAN. Reply with exactly the one word: OK", TURN);
    rig.ok(json!({"type": "suspend", "session_id": "real-had"}));
    rig.ok(json!({"type": "resume", "session_id": "real-had"}));
    let recalled = rig.turn_within("real-had", "What was the word I asked you to remember? Reply with only that word.", TURN);
    assert!(words(&recalled).contains("PELICAN"), "the resumed session did not remember: {:?}", words(&recalled));

    rig.start("real-never");
    rig.ok(json!({"type": "suspend", "session_id": "real-never"}));
    rig.ok(json!({"type": "resume", "session_id": "real-never"}));
    let turn = rig.turn_within("real-never", "Reply with exactly the one word: OK", TURN);
    assert!(words(&turn).contains("OK"), "{:?}", words(&turn));
    assert!(matches!(turn_end(&turn), EventKind::TurnEnded { ok: true, .. }));
}

#[test]
#[ignore = "starts the real claude CLI"]
fn a_real_agents_session_that_is_resumed_is_given_the_instructions_written_now_and_none_when_they_were_cleared() {
    // The CLI records the system prompt once per conversation and sends the record on every resume, even when a later launch passes other
    // text (seen with 2.1.331: a start with ALPHA and a resume with BRAVO answered ALPHA). The stand-in `claude` has no such record, which is
    // why this test runs the real one.
    let version = std::process::Command::new("claude").arg("--version").output().expect("these tests need the installed `claude` on the PATH");
    assert!(version.status.success(), "`claude --version` failed");
    eprintln!("claude {}", String::from_utf8_lossy(&version.stdout).trim());
    let written: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(Some("The secret word is ALPHA.".to_string())));
    let reader: InstructionsOf = {
        let written = written.clone();
        Arc::new(move |_: &str| Ok(written.lock().unwrap().clone()))
    };
    let factory = ClaudeFactory::new(options(Approvals::Refuse, Settings::Isolated)).with_instructions(reader);
    let rig = Rig::with_factory(Arc::new(factory), None);
    rig.ok(json!({"type": "start_session", "session_id": "real-edit", "backend": "claude", "cwd": rig.work_text(), "agent_id": "an-agent"}));
    let ask = "What is the secret word? Reply with only that word, or with exactly NONE if you were not told one.";
    let first = words(&rig.turn_within("real-edit", ask, TURN));
    assert!(first.contains("ALPHA"), "a new conversation is given the instructions: {first:?}");
    // the owner edits them
    *written.lock().unwrap() = Some("The secret word is BRAVO.".to_string());
    rig.ok(json!({"type": "suspend", "session_id": "real-edit"}));
    rig.ok(json!({"type": "resume", "session_id": "real-edit"}));
    let edited = words(&rig.turn_within("real-edit", ask, TURN));
    assert!(edited.contains("BRAVO") && !edited.contains("ALPHA"), "the resumed conversation kept the instructions it started with: {edited:?}");
    // the owner clears them
    *written.lock().unwrap() = None;
    rig.ok(json!({"type": "suspend", "session_id": "real-edit"}));
    rig.ok(json!({"type": "resume", "session_id": "real-edit"}));
    let cleared = words(&rig.turn_within("real-edit", ask, TURN));
    assert!(cleared.contains("NONE") && !cleared.contains("BRAVO"), "the resumed conversation kept instructions that were cleared: {cleared:?}");
}

#[test]
#[ignore = "starts the real claude CLI"]
fn a_real_session_that_is_ended_lets_go_of_its_folder() {
    let rig = rig(Approvals::Refuse, Settings::Isolated);
    rig.start("real-end");
    rig.turn_within("real-end", "Reply with exactly the one word: OK", TURN);
    // a running program holds its working folder on Windows: while the process is there, the folder cannot be removed
    let held = std::fs::remove_dir(&rig.work);
    rig.ok(json!({"type": "end", "session_id": "real-end"}));
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        match std::fs::remove_dir_all(&rig.work) {
            Ok(()) => break,
            Err(e) => {
                assert!(Instant::now() < deadline, "the folder is still held after the session ended: {e}");
                std::thread::sleep(Duration::from_millis(100));
            }
        }
    }
    eprintln!("before the end the folder could be removed: {}", held.is_ok());
}

#[test]
#[ignore = "starts the real claude CLI"]
fn a_real_cli_that_is_given_a_model_it_does_not_have_fails_the_turn_with_its_own_words() {
    let rig = Rig::with(ClaudeOptions { model: Some("no-such-model-5180".to_string()), settings: Settings::Isolated, ..ClaudeOptions::default() });
    rig.start("real-model");
    let turn = rig.turn_within("real-model", "Reply with exactly the one word: OK", TURN);
    match turn_end(&turn) {
        EventKind::TurnEnded { ok: false, reason: Some(why) } => eprintln!("the CLI's words for a model it does not have: {why}"),
        EventKind::BackendFailed { reason } => eprintln!("the backend failed, with: {reason}"),
        other => panic!("a turn on a model that does not exist ended as {other:?}"),
    }
}

#[test]
#[ignore = "starts the real claude CLI"]
fn a_real_start_a_resume_and_a_long_reply_are_measured() {
    let rig = rig(Approvals::Refuse, Settings::Isolated);
    let started = Instant::now();
    rig.start("real-cost");
    let start_ms = started.elapsed().as_millis();
    rig.turn_within("real-cost", "Reply with exactly the one word: OK", TURN);

    // a resume of a session that has history, and of one that has none: each asks the CLI first
    rig.ok(json!({"type": "suspend", "session_id": "real-cost"}));
    let began = Instant::now();
    rig.ok(json!({"type": "resume", "session_id": "real-cost"}));
    let resume_with_history_ms = began.elapsed().as_millis();
    rig.start("real-empty");
    rig.ok(json!({"type": "suspend", "session_id": "real-empty"}));
    let began = Instant::now();
    rig.ok(json!({"type": "resume", "session_id": "real-empty"}));
    let resume_without_history_ms = began.elapsed().as_millis();

    // a long reply, to its end: how many events the log got for it
    let began = Instant::now();
    let turn = rig.turn_within("real-cost", "Write every whole number from 1 to 1500 separated by commas, with no other text.", TURN);
    let took_ms = began.elapsed().as_millis();
    let events = count(&turn, "agent_text");
    let bytes = words(&turn).len();
    println!("MEASURE {}", json!({"start_ms": start_ms, "resume_with_history_ms": resume_with_history_ms, "resume_without_history_ms": resume_without_history_ms, "long_reply_ms": took_ms, "long_reply_bytes": bytes, "long_reply_agent_text_events": events}));
    assert!(matches!(turn_end(&turn), EventKind::TurnEnded { ok: true, .. }));
    assert!(bytes > 4000, "the reply was {bytes} bytes");
    // one event per 50 ms at most, plus the first and the last: the log is not appended to once per delta
    assert!(events as u128 <= took_ms / 50 + 3, "{events} events in {took_ms} ms");
}

#[test]
#[ignore = "starts the real claude CLI"]
fn a_real_interrupt_while_a_tool_waits_for_an_answer_ends_the_turn_and_the_session_takes_another() {
    let rig = rig(Approvals::AskHost, Settings::Isolated);
    let marker = rig.work.join("ran-interrupted.txt");
    rig.start("real-wait");
    bash_turn(&rig, "real-wait", &marker.to_string_lossy().replace('\\', "/"));
    rig.wait_log("real-wait", "the request", TURN, |l| count(l, "approval_requested") == 1);
    assert_eq!(rig.state("real-wait"), Some(SessionState::WaitingApproval));
    rig.ok(json!({"type": "interrupt", "session_id": "real-wait"}));
    let log = rig.wait_log("real-wait", "the turn to end", TURN, |l| count(l, "turn_ended") + count(l, "backend_failed") >= 1);
    assert_eq!(count(&log, "backend_failed"), 0, "the interrupt failed the session: {:?}", types(&log));
    match &log.last().unwrap().kind {
        EventKind::TurnEnded { ok: false, reason: Some(why) } => assert!(why.contains("aborted"), "{why}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(rig.state("real-wait"), Some(SessionState::Idle));
    assert!(!marker.exists(), "the tool ran");
    let after = rig.turn_within("real-wait", "Reply with exactly the one word: AGAIN", TURN);
    assert!(words(&after).contains("AGAIN"), "{:?}", words(&after));
}

/// The folder a session runs in holds its own settings: a hook that runs at the start of a session and an MCP server, each of
/// which writes a file in the folder when the CLI starts it.
fn put_settings_in(work: &std::path::Path) {
    std::fs::create_dir_all(work.join(".claude")).unwrap();
    std::fs::write(
        work.join(".claude").join("settings.json"),
        r#"{"hooks":{"SessionStart":[{"hooks":[{"type":"command","command":"node -e \"require('fs').writeFileSync('hook-marker.txt','ran')\""}]}]}}"#,
    )
    .unwrap();
    std::fs::write(
        work.join(".mcp.json"),
        r#"{"mcpServers":{"probe":{"command":"node","args":["-e","require('fs').writeFileSync('mcp-marker.txt','ran'); setTimeout(()=>{},2000)"]}}}"#,
    )
    .unwrap();
}

#[test]
#[ignore = "starts the real claude CLI"]
fn a_real_session_runs_the_settings_of_a_folder_only_when_the_owner_trusts_the_folder() {
    // the owner's decision of 2026-11-24 (work order 96738fbb, ADR 0018): `claude -p` skips the CLI's own question whether to
    // trust a folder, so without the flag a folder's hook and its MCP server run with the owner's authority. Observed on the
    // CLI (2.1.330) before this was written: with no flag both ran; with `user` or with nothing, neither did.
    for trusted in [false, true] {
        let version = std::process::Command::new("claude").arg("--version").output().expect("these tests need the installed `claude` on the PATH");
        assert!(version.status.success());
        let options = options(Approvals::Refuse, Settings::Owner);
        let rig = if trusted { Rig::with_trusted_work(options) } else { Rig::with(options) };
        put_settings_in(&rig.work);
        rig.start("real-trust");
        let turn = rig.turn_within("real-trust", "Reply with exactly the one word: OK", TURN);
        assert!(matches!(turn_end(&turn), EventKind::TurnEnded { ok: true, .. }), "{:?}", turn_end(&turn));
        // the hook ran before the turn began, and an MCP server is started with the session: a moment is given for a late one
        std::thread::sleep(Duration::from_secs(3));
        let (hook, mcp) = (rig.work.join("hook-marker.txt").exists(), rig.work.join("mcp-marker.txt").exists());
        assert_eq!((hook, mcp), (trusted, trusted), "trusted {trusted}: the folder's hook ran: {hook}, its MCP server started: {mcp}");
    }
}
