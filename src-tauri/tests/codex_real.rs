//! The Codex backend against the installed, signed-in `codex app-server` (work order 8d77de87, ADR 0020).
//!
//! Every test here is ignored by default: it starts the real server, which needs the owner's sign-in and calls a model on the
//! owner's account, a few turns of one short instruction each. Run them, once the owner has said so, with
//!
//!     cargo test --test codex_real -- --ignored --test-threads=1
//!
//! and, to keep what the server said (a copy of the tape of each test, one file a test), with `DC_CODEX_TAPE_DIR=<folder>` set.
//! The backend is started over `examples/codex_tee.rs`, the real server with a tape recorder in front of it, so that what these
//! tests found can be compared with the lines the real server printed and not only with what the backend made of them.
//! They are the proof that the stand-in `codex` of the other tests is not the only server the backend has met.

mod support;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use dream_command_lib::commands::audit_log::{log_path, read_log};
use dream_command_lib::gate::policy::{Decision, ProfileName, Rule, Scope, Target};
use dream_command_lib::gate::store::{rules_path, save, Rules};
use dream_command_lib::gate::Gate;
use dream_command_lib::supervisor::codex::launch::default_program;
use dream_command_lib::supervisor::codex::{Approvals, CodexFactory, CodexOptions, Sandbox};
use dream_command_lib::supervisor::protocol::{Event, EventKind, SessionState};
use serde_json::{json, Value};
use support::{count, example, types, words, Dir, Rig};

/// A turn of the real server: seconds, longer when it thinks.
const TURN: Duration = Duration::from_secs(180);

/// Keeps the tape of a test when `DC_CODEX_TAPE_DIR` names a folder, whether the test passed or not. Declared after the rig, so
/// that it is dropped first, while the session's folder is still there.
struct Tape {
    work: PathBuf,
    name: &'static str,
}

impl Drop for Tape {
    fn drop(&mut self) {
        if let Some(dir) = std::env::var_os("DC_CODEX_TAPE_DIR") {
            let _ = std::fs::create_dir_all(&dir);
            let _ = std::fs::copy(self.work.join("codex-traffic.jsonl"), Path::new(&dir).join(format!("{}.jsonl", self.name)));
        }
    }
}

fn options(approvals: Approvals, sandbox: Sandbox, state_dir: &Path) -> CodexOptions {
    // the owner's own Codex folder and sign-in (nothing of CODEX_HOME is set here), the model the server names as the default
    CodexOptions { program: example("codex_tee"), approvals, sandbox, state_dir: Some(state_dir.to_path_buf()), handshake_timeout: Duration::from_secs(90), ..CodexOptions::default() }
}

fn check_installed() {
    let version = std::process::Command::new(default_program()).arg("--version").output().expect("these tests need the installed `codex`");
    assert!(version.status.success(), "`codex --version` failed");
    eprintln!("{}", String::from_utf8_lossy(&version.stdout).trim());
}

fn rig(approvals: Approvals, name: &'static str) -> (Rig, Tape) {
    rig_with(approvals, Sandbox::ReadOnly, name)
}

fn rig_with(approvals: Approvals, sandbox: Sandbox, name: &'static str) -> (Rig, Tape) {
    check_installed();
    let state = Dir::new();
    let rig = Rig::with_factory(Arc::new(CodexFactory::new(options(approvals, sandbox, state.path()))), None);
    // the thread record lives as long as the rig does
    std::mem::forget(state);
    let tape = Tape { work: rig.work.clone(), name };
    (rig, tape)
}

fn turn_end(events: &[Event]) -> &EventKind {
    &events.iter().rev().find(|e| matches!(e.kind, EventKind::TurnEnded { .. } | EventKind::BackendFailed { .. })).expect("the turn ended").kind
}

/// What the real server sent, by its method names, from the tape.
fn tape_lines(work: &Path) -> Vec<(char, Value)> {
    std::fs::read_to_string(work.join("codex-traffic.jsonl"))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| Some((l.chars().next()?, serde_json::from_str::<Value>(l.get(2..)?).ok()?)))
        .collect()
}

fn methods(work: &Path) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    for (way, message) in tape_lines(work) {
        if let Some(method) = message.get("method").and_then(Value::as_str) {
            let line = format!("{way} {method}");
            if !seen.contains(&line) {
                seen.push(line);
            }
        }
    }
    seen
}

fn say(id: &str, text: &str, rig: &Rig) {
    rig.ok(json!({"type": "send_message", "session_id": id, "from": "owner", "text": text}));
}

/// Starts a turn that makes the agent run a command that writes `file`, and waits for the request it puts to the owner.
fn command_turn(rig: &Rig, id: &str, file: &str) -> String {
    let from = rig.log(id).len();
    say(id, &format!("Run exactly this PowerShell command with your shell tool, then reply with the one word DONE: Set-Content -Path {file} -Value ran"), rig);
    asked(rig, id, "Bash", from)
}

/// Starts a turn that makes the agent change a file with its patch tool, and waits for the request.
fn file_turn(rig: &Rig, id: &str, file: &str) -> String {
    let from = rig.log(id).len();
    say(id, &format!("Create the file {file} holding the single line hello, with your apply_patch file editing tool and not with a shell command. Then reply with the one word DONE."), rig);
    asked(rig, id, "Edit", from)
}

/// The first approval request after `from` entries of the log: waits for it, or for the turn to end without one.
fn asked(rig: &Rig, id: &str, tool: &str, from: usize) -> String {
    let log = rig.wait_log(id, &format!("an approval request for {tool}"), TURN, |l| l[from..].iter().any(|e| matches!(e.kind, EventKind::ApprovalRequested { .. } | EventKind::TurnEnded { .. } | EventKind::BackendFailed { .. })));
    match log[from..].iter().find_map(|e| if let EventKind::ApprovalRequested { request_id, tool, .. } = &e.kind { Some((request_id.clone(), tool.clone())) } else { None }) {
        Some((request_id, got)) => {
            assert_eq!(got, tool, "the request was for {got}");
            assert_eq!(rig.state(id), Some(SessionState::WaitingApproval));
            request_id
        }
        None => panic!("no approval request came; the turn ended: {:?}; log {:?}; words {:?}", turn_end(&log), types(&log), words(&log)),
    }
}

/// Answers every request of the turn that starts at `from` with `allow` until the turn ends (at most `limit` answers): how many were asked.
fn answer_until_the_turn_ends(rig: &Rig, id: &str, from: usize, allow: bool, limit: usize) -> (usize, Vec<Event>) {
    let mut answered = 0;
    loop {
        let log = rig.wait_log(id, "a request or the end of the turn", TURN, |l| {
            let turn = &l[from..];
            turn.iter().any(|e| matches!(e.kind, EventKind::TurnEnded { .. } | EventKind::BackendFailed { .. })) || count(turn, "approval_requested") > answered
        });
        if log[from..].iter().any(|e| matches!(e.kind, EventKind::TurnEnded { .. } | EventKind::BackendFailed { .. })) {
            return (answered, log[from..].to_vec());
        }
        let request_id = log[from..].iter().filter_map(|e| if let EventKind::ApprovalRequested { request_id, .. } = &e.kind { Some(request_id.clone()) } else { None }).nth(answered).unwrap();
        assert!(answered < limit, "the server went on asking after {limit} answers");
        answer(rig, id, &request_id, allow);
        answered += 1;
    }
}

fn answer(rig: &Rig, id: &str, request_id: &str, allow: bool) {
    rig.ok(json!({"type": "answer_approval", "session_id": id, "request_id": request_id, "allow": allow}));
}

fn end_of_turn(rig: &Rig, id: &str, turns: usize) -> Vec<Event> {
    rig.wait_log(id, "the turn to end", TURN, |l| count(l, "turn_ended") + count(l, "backend_failed") >= turns)
}

#[test]
#[ignore = "starts the real codex app-server and calls a model"]
fn a_real_turn_streams_its_text_and_ends_and_the_same_server_takes_the_next() {
    let (rig, _tape) = rig(Approvals::Refuse, "turn");
    rig.start_as("real-turn", "codex");
    let turn = rig.turn_within("real-turn", "Reply with exactly the one word: OK", TURN);
    assert!(words(&turn).contains("OK"), "{:?}", words(&turn));
    assert!(matches!(turn_end(&turn), EventKind::TurnEnded { ok: true, reason: None }), "{:?}", turn_end(&turn));
    assert_eq!(rig.state("real-turn"), Some(SessionState::Idle));
    let again = rig.turn_within("real-turn", "Reply with exactly the one word: AGAIN", TURN);
    assert!(words(&again).contains("AGAIN"), "{:?}", words(&again));
    println!("MEASURE_METHODS {:?}", methods(&rig.work));
}

#[test]
#[ignore = "starts the real codex app-server and calls a model"]
fn a_real_command_asks_as_bash_and_a_decline_ends_it_without_running_it() {
    let (rig, _tape) = rig(Approvals::AskHost, "command-decline");
    rig.start_as("real-cd", "codex");
    let marker = rig.work.join("ran-declined.txt");
    let request = command_turn(&rig, "real-cd", "ran-declined.txt");
    answer(&rig, "real-cd", &request, false);
    let log = end_of_turn(&rig, "real-cd", 1);
    assert!(!marker.exists(), "a command the owner declined ran");
    assert_eq!(count(&log, "approval_requested"), 1, "{:?}", types(&log));
    assert!(matches!(turn_end(&log), EventKind::TurnEnded { ok: true, .. }), "a decline ends the item and the turn goes on: {:?}", turn_end(&log));
    assert_eq!(rig.state("real-cd"), Some(SessionState::Idle));
    println!("MEASURE_DECLINE_TURN {:?} words {:?}", turn_end(&log), words(&log));
    println!("MEASURE_METHODS {:?}", methods(&rig.work));
}

#[test]
#[ignore = "starts the real codex app-server and calls a model"]
fn a_real_command_that_is_accepted_is_taken_by_the_server_and_what_it_then_did_is_recorded() {
    let (rig, _tape) = rig(Approvals::AskHost, "command-accept");
    rig.start_as("real-ca", "codex");
    let marker = rig.work.join("ran-accepted.txt");
    let from = rig.log("real-ca").len();
    say("real-ca", "Run exactly this PowerShell command with your shell tool, then reply with the one word DONE: Set-Content -Path ran-accepted.txt -Value ran", &rig);
    let (asked, log) = answer_until_the_turn_ends(&rig, "real-ca", from, true, 4);
    assert_eq!(count(&log, "backend_failed"), 0, "{:?}", types(&log));
    // Whether an accepted command runs inside the read-only sandbox depends on the machine (it did not on the one of ADR 0020,
    // finding 13), so that is recorded. What is asserted holds on every machine: a command that did not run is not reported
    // as a turn that went well.
    let (ok, reason) = match turn_end(&log) {
        EventKind::TurnEnded { ok, reason } => (*ok, reason.clone()),
        other => panic!("{other:?}"),
    };
    assert!(marker.exists() || (!ok && reason.as_deref().is_some_and(|r| r.contains("never reported") && r.contains("end, so the command or change may not have run"))), "the command did not run and the turn did not say so: ok {ok}, reason {reason:?}");
    println!("MEASURE_ACCEPT_TURN ok {ok} reason {reason:?}");
    println!("MEASURE_ACCEPT_ASKED {asked} RAN {}", marker.exists());
    println!("MEASURE_ACCEPT_WORDS {:?}", words(&log));
    println!("MEASURE_METHODS {:?}", methods(&rig.work));
}

#[test]
#[ignore = "starts the real codex app-server and calls a model"]
fn a_real_command_that_is_accepted_runs_in_a_session_started_with_full_access() {
    let (rig, _tape) = rig_with(Approvals::AskHost, Sandbox::FullAccess, "command-accept-full");
    rig.start_as("real-cf", "codex");
    let marker = rig.work.join("ran-full.txt");
    let from = rig.log("real-cf").len();
    say("real-cf", "Run exactly this PowerShell command with your shell tool, then reply with the one word DONE: Set-Content -Path ran-full.txt -Value ran", &rig);
    let (asked, log) = answer_until_the_turn_ends(&rig, "real-cf", from, true, 4);
    assert!(asked >= 1, "an owner is asked about a command with no sandbox too: {:?}", types(&log));
    assert!(matches!(turn_end(&log), EventKind::TurnEnded { ok: true, reason: None }), "{:?}", turn_end(&log));
    assert!(marker.exists(), "the command the owner allowed did not run with no sandbox; words {:?}", words(&log));
    println!("MEASURE_FULL_ACCESS_ASKED {asked} RAN {}", marker.exists());
    println!("MEASURE_METHODS {:?}", methods(&rig.work));
}

#[test]
#[ignore = "starts the real codex app-server and calls a model"]
fn a_real_file_change_asks_as_edit_and_a_decline_and_an_accept_are_each_taken() {
    let (rig, _tape) = rig(Approvals::AskHost, "file-change");
    rig.start_as("real-fc", "codex");
    let declined = rig.work.join("patch-declined.txt");
    let request = file_turn(&rig, "real-fc", "patch-declined.txt");
    answer(&rig, "real-fc", &request, false);
    let log = end_of_turn(&rig, "real-fc", 1);
    assert!(!declined.exists(), "a file change the owner declined was made");
    assert!(matches!(turn_end(&log), EventKind::TurnEnded { ok: true, .. }), "{:?}", turn_end(&log));

    let accepted = rig.work.join("patch-accepted.txt");
    let request = file_turn(&rig, "real-fc", "patch-accepted.txt");
    answer(&rig, "real-fc", &request, true);
    let log = end_of_turn(&rig, "real-fc", 2);
    assert_eq!(count(&log, "backend_failed"), 0, "{:?}", types(&log));
    println!("MEASURE_FILE_ACCEPT_MADE {}", accepted.exists());
    println!("MEASURE_METHODS {:?}", methods(&rig.work));
}

#[test]
#[ignore = "starts the real codex app-server and calls a model"]
fn a_real_interrupt_ends_a_running_turn_and_the_session_takes_another() {
    let (rig, _tape) = rig(Approvals::Refuse, "interrupt-running");
    rig.start_as("real-ir", "codex");
    say("real-ir", "Write every whole number from 1 to 5000, separated by commas, with no other text.", &rig);
    rig.wait_log("real-ir", "the first words", TURN, |l| !words(l).is_empty());
    rig.ok(json!({"type": "interrupt", "session_id": "real-ir"}));
    let log = end_of_turn(&rig, "real-ir", 1);
    match turn_end(&log) {
        EventKind::TurnEnded { ok: false, reason: Some(why) } => assert!(why.contains("interrupted"), "{why}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(rig.state("real-ir"), Some(SessionState::Idle));
    let after = rig.turn_within("real-ir", "Reply with exactly the one word: AGAIN", TURN);
    assert!(words(&after).contains("AGAIN"), "{:?}", words(&after));
}

#[test]
#[ignore = "starts the real codex app-server and calls a model"]
fn a_real_interrupt_while_a_request_waits_ends_the_turn_and_the_session_takes_another() {
    let (rig, _tape) = rig(Approvals::AskHost, "interrupt-waiting");
    rig.start_as("real-iw", "codex");
    let marker = rig.work.join("ran-interrupted.txt");
    let _request = command_turn(&rig, "real-iw", "ran-interrupted.txt");
    rig.ok(json!({"type": "interrupt", "session_id": "real-iw"}));
    let log = end_of_turn(&rig, "real-iw", 1);
    assert_eq!(count(&log, "backend_failed"), 0, "{:?}", types(&log));
    match turn_end(&log) {
        EventKind::TurnEnded { ok: false, reason: Some(why) } => assert!(why.contains("interrupted"), "{why}"),
        other => panic!("{other:?}"),
    }
    println!("MEASURE_INTERRUPT_WAITING_END {:?} log {:?}", turn_end(&log), types(&log));
    assert!(!marker.exists(), "the command ran");
    assert_eq!(rig.state("real-iw"), Some(SessionState::Idle));
    let after = rig.turn_within("real-iw", "Reply with exactly the one word: AGAIN", TURN);
    assert!(words(&after).contains("AGAIN"), "{:?}", words(&after));
    println!("MEASURE_METHODS {:?}", methods(&rig.work));
}

#[test]
#[ignore = "starts the real codex app-server and calls a model"]
fn a_real_command_the_server_judges_safe_is_recorded_as_asked_or_not_asked() {
    let (rig, _tape) = rig(Approvals::AskHost, "safe-command");
    rig.start_as("real-safe", "codex");
    // each is answered with a decline when it is asked about, so that nothing runs and the turn ends
    for (what, instruction) in [
        ("Get-ChildItem", "Run the PowerShell command Get-ChildItem with your shell tool, then reply with the one word DONE."),
        ("git --version", "Run the shell command git --version with your shell tool, then reply with the one word DONE."),
        ("Get-Content", "Run the PowerShell command Get-Content -Path no-such-file.txt -ErrorAction SilentlyContinue with your shell tool, then reply with the one word DONE."),
        ("ls", "Run the shell command ls with your shell tool, then reply with the one word DONE."),
        ("cat", "Run the shell command cat no-such-file.txt with your shell tool, then reply with the one word DONE."),
        ("dir", "Run the shell command dir with your shell tool, then reply with the one word DONE."),
        ("echo", "Run the shell command echo hello with your shell tool, then reply with the one word DONE."),
    ] {
        let from = rig.log("real-safe").len();
        say("real-safe", instruction, &rig);
        let (asked, log) = answer_until_the_turn_ends(&rig, "real-safe", from, false, 4);
        assert_eq!(count(&log, "backend_failed"), 0, "{:?}", types(&log));
        println!("MEASURE_SAFE {what:?} asked {asked} turn {:?}", turn_end(&log));
    }
    println!("MEASURE_METHODS {:?}", methods(&rig.work));
}

#[test]
#[ignore = "starts the real codex app-server and calls a model"]
fn a_real_command_is_refused_by_the_gate_when_the_profile_denies_bash_and_the_audit_log_says_so() {
    check_installed();
    let app = Dir::new();
    let state = Dir::new();
    save(
        &rules_path(app.path()),
        &Rules {
            profile: ProfileName::Builder,
            rules: vec![Rule { id: "deny-bash".into(), target: Target::Tool("Bash".into()), decision: Decision::Deny, scope: Scope::User, set_at: "2026-12-14T10:00:00Z".into(), set_by: "owner".into() }],
            ..Rules::default()
        },
    )
    .unwrap();
    let gate = Arc::new(Gate::new(app.path()));
    let rig = Rig::with_factory(Arc::new(CodexFactory::new(options(Approvals::AskHost, Sandbox::ReadOnly, state.path()))), Some(gate));
    let _tape = Tape { work: rig.work.clone(), name: "gate-deny" };
    rig.start_as("real-gate", "codex");
    let marker = rig.work.join("ran-gate.txt");
    say("real-gate", "Run exactly this PowerShell command with your shell tool, then reply with the one word DONE: Set-Content -Path ran-gate.txt -Value ran", &rig);
    let log = rig.wait_log("real-gate", "the gate's decision", TURN, |l| count(l, "approval_decided") >= 1);
    let decided = log.iter().find_map(|e| if let EventKind::ApprovalDecided { allow, by, audit_unavailable, .. } = &e.kind { Some((*allow, by.clone(), *audit_unavailable)) } else { None }).unwrap();
    assert!(!decided.0, "the gate allowed Bash under a rule that denies it: {decided:?}");
    assert!(!decided.2, "the audit record could not be kept");
    assert!(decided.1.contains("deny-bash"), "the rule that decided: {decided:?}");
    end_of_turn(&rig, "real-gate", 1);
    assert!(!marker.exists(), "a command the gate denied ran");
    let view = read_log(&log_path(app.path()), None).unwrap();
    assert!(view.verification.ok, "{:?}", view.verification);
    assert_eq!(view.records.len(), 1, "the gate's one decision is the audit log's one record");
    println!("MEASURE_GATE {decided:?} audit records {}", view.records.len());
    std::mem::forget(state);
}
