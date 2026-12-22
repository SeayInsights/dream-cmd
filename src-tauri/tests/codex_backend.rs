//! The Codex backend run as a supervisor backend (work order dab32c88, ADR 0020): real processes (the stand-in `codex app-server`
//! of `examples/fake_codex.rs`, which speaks the messages the installed CLI printed), the backend on its own, and the real
//! supervisor with its real log and its real approval gate in front of it. `tests/codex_protocol.rs` holds what needs no process.

mod support;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use dream_command_lib::gate::policy::ProfileName;
use dream_command_lib::gate::store::{rules_path, save, Rules};
use dream_command_lib::gate::Gate;
use dream_command_lib::supervisor::backend::{BackendEvent, BackendFactory, BackendSink, SessionBackend, StartSpec};
use dream_command_lib::supervisor::codex::{Approvals, CodexFactory, CodexOptions, McpServers, Sandbox};
use dream_command_lib::supervisor::protocol::{EventKind, SessionState};
use serde_json::{json, Value};
use support::{count, types, fake_codex, in_thread, pid_in, process_alive, wait_gone, wait_until, within, words, Dir, Rig, WAIT};

type Events = Arc<Mutex<Vec<BackendEvent>>>;

/// The owner's Codex folder as these tests see it: one made here, with two MCP servers in its configuration, so that what the
/// backend does with a configured server is the same on every machine. Set once, for the whole run (the same folder every run, so that none is left behind each time), together with the keys a
/// process must never be given.
fn hermetic_home() {
    static HOME: OnceLock<PathBuf> = OnceLock::new();
    HOME.get_or_init(|| {
        let home = std::env::temp_dir().join("dc-codex-home-for-tests".to_string());
        std::fs::create_dir_all(&home).unwrap();
        std::fs::write(home.join("config.toml"), "model = \"configured-default\"\n\n[mcp_servers.alpha]\ncommand = \"x\"\n\n[mcp_servers.\"beta-two\"]\nurl = \"http://y\"\n").unwrap();
        std::env::set_var("CODEX_HOME", &home);
        std::env::set_var("OPENAI_API_KEY", "sk-test-must-not-reach-the-process");
        std::env::set_var("GITHUB_TOKEN", "ghp_test_must_not_reach_the_process");
        home
    });
}

fn options() -> CodexOptions {
    hermetic_home();
    CodexOptions { program: fake_codex(), ..CodexOptions::default() }
}

fn spec(session: &str, dir: &Dir, resume: bool, had_messages: bool) -> StartSpec {
    StartSpec { session_id: session.to_string(), backend: "codex".to_string(), cwd: dir.text(), resume, had_messages, agent_id: None, model: None }
}

fn sink_of(events: &Events) -> BackendSink {
    let events = events.clone();
    Arc::new(move |e| events.lock().unwrap().push(e))
}

fn start_in(dir: &Dir, options: CodexOptions, session: &str, resume: bool, had_messages: bool) -> Result<(Arc<dyn SessionBackend>, Events), String> {
    let events: Events = Arc::new(Mutex::new(Vec::new()));
    let backend = CodexFactory::new(options).start(&spec(session, dir, resume, had_messages), sink_of(&events))?;
    Ok((backend, events))
}

/// A backend over the stand-in, in a new folder (where the stand-in writes down what it was given).
fn direct() -> (Arc<dyn SessionBackend>, Events, Dir) {
    direct_with(options())
}

fn direct_with(options: CodexOptions) -> (Arc<dyn SessionBackend>, Events, Dir) {
    let dir = Dir::new();
    let (backend, events) = start_in(&dir, options, "d1", false, false).unwrap_or_else(|e| panic!("did not start: {e}"));
    (backend, events, dir)
}

fn asking() -> CodexOptions {
    CodexOptions { approvals: Approvals::AskHost, ..options() }
}

fn send_within(backend: &Arc<dyn SessionBackend>, text: &str) -> Result<(), String> {
    let (backend, said) = (backend.clone(), text.to_string());
    within(&in_thread(move || backend.send(&said)), Duration::from_secs(45), &format!("handing {text:?} to the backend"))
}

fn text_so_far(events: &Events) -> String {
    events.lock().unwrap().iter().filter_map(|e| if let BackendEvent::Text(t) = e { Some(t.clone()) } else { None }).collect()
}

fn requests(events: &Events) -> Vec<(String, String)> {
    events.lock().unwrap().iter().filter_map(|e| if let BackendEvent::ApprovalRequested { request_id, tool, .. } = e { Some((request_id.clone(), tool.clone())) } else { None }).collect()
}

fn ends(events: &Events) -> Vec<(bool, Option<String>)> {
    events.lock().unwrap().iter().filter_map(|e| if let BackendEvent::TurnEnded { ok, reason } = e { Some((*ok, reason.clone())) } else { None }).collect()
}

fn failures(events: &Events) -> Vec<String> {
    events.lock().unwrap().iter().filter_map(|e| if let BackendEvent::Failed(r) = e { Some(r.clone()) } else { None }).collect()
}

fn withdrawn(events: &Events) -> Vec<String> {
    events.lock().unwrap().iter().filter_map(|e| if let BackendEvent::ApprovalWithdrawn { request_id } = e { Some(request_id.clone()) } else { None }).collect()
}

fn wait_end(events: &Events, n: usize) {
    wait_until(&format!("turn {n} to end"), WAIT, || ends(events).len() >= n);
}

/// What the stand-in wrote down in its working folder, a line at a time.
fn received(folder: &Path) -> Vec<Value> {
    std::fs::read_to_string(folder.join("received.jsonl")).unwrap_or_default().lines().map(|l| serde_json::from_str(l).unwrap()).collect()
}

fn received_key(folder: &Path, key: &str) -> Vec<Value> {
    received(folder).into_iter().filter_map(|v| v.get(key).cloned()).collect()
}

// ---- a session starts ---------------------------------------------------------------------------------------------

#[test]
fn a_turn_runs_in_a_real_process_and_its_words_and_its_end_come_in_order() {
    let (backend, events, dir) = direct();
    send_within(&backend, "say hello brave world").unwrap();
    wait_end(&events, 1);
    assert_eq!(text_so_far(&events), "hello brave world ");
    let log = events.lock().unwrap().clone();
    assert!(matches!(log.last().unwrap(), BackendEvent::TurnEnded { ok: true, reason: None }), "{log:?}");
    assert!(backend.interrupt().is_err(), "the turn is over: there is nothing to interrupt");
    assert!(log[..log.len() - 1].iter().all(|e| matches!(e, BackendEvent::Text(_))), "{log:?}");
    // a second turn goes to the same process and the same thread
    send_within(&backend, "say again").unwrap();
    wait_end(&events, 2);
    assert!(text_so_far(&events).ends_with("again "));
    let turns = received_key(dir.path(), "turn/start");
    assert_eq!(turns.len(), 2);
    assert_eq!(turns[0]["threadId"], turns[1]["threadId"]);
    assert_eq!(received_key(dir.path(), "thread/start").len(), 1, "one thread for the session");
    backend.stop();
}

#[test]
fn what_is_not_ascii_arrives_whole() {
    let (backend, events, _dir) = direct();
    send_within(&backend, "say héllo 🦜 wörld 名前").unwrap();
    wait_end(&events, 1);
    assert_eq!(text_so_far(&events), "héllo 🦜 wörld 名前 ");
    backend.stop();
}

#[test]
fn the_process_is_started_in_the_session_folder_with_the_policy_and_the_sandbox_the_options_name() {
    let (backend, _events, dir) = direct_with(asking());
    let start = &received_key(dir.path(), "thread/start")[0];
    assert_eq!(start["approvalPolicy"], "untrusted");
    assert_eq!(start["sandbox"], "read-only");
    assert_eq!(start["cwd"], dir.text().as_str(), "the session's folder");
    backend.stop();
    let (backend, _events, dir) = direct_with(CodexOptions { approvals: Approvals::Refuse, ..options() });
    let start = &received_key(dir.path(), "thread/start")[0];
    assert_eq!((start["approvalPolicy"].as_str(), start["sandbox"].as_str()), (Some("never"), Some("read-only")));
    backend.stop();
}

#[test]
fn the_model_named_is_used_else_the_accounts_default_and_never_the_owner_s_configured_one() {
    let (backend, _e, dir) = direct();
    assert_eq!(received_key(dir.path(), "thread/start")[0]["model"], "fake-default", "model/list's default; the configuration says `configured-default`");
    backend.stop();
    let (backend, _e, dir) = direct_with(CodexOptions { model: Some("plain-one".to_string()), ..options() });
    assert_eq!(received_key(dir.path(), "thread/start")[0]["model"], "plain-one");
    backend.stop();
}

#[test]
fn an_account_with_no_model_to_use_is_a_start_that_fails_and_says_why() {
    let dir = Dir::new();
    std::fs::write(dir.path().join("fake_codex.flags"), "no-models\n").unwrap();
    let err = start_in(&dir, options(), "d1", false, false).err().expect("no model, no session");
    assert!(err.contains("lists no model"), "{err}");
}

#[test]
fn a_model_the_account_refuses_ends_the_turn_with_the_server_s_own_words() {
    let (backend, events, _dir) = direct_with(CodexOptions { model: Some("refused-model".to_string()), ..options() });
    send_within(&backend, "say hi").unwrap();
    wait_end(&events, 1);
    let (ok, reason) = ends(&events).remove(0);
    assert!(!ok);
    assert!(reason.unwrap().contains("model_not_found"), "the owner is told what the server said");
    assert_eq!(text_so_far(&events), "");
    backend.stop();
}

#[test]
fn a_process_that_ends_before_it_answers_is_a_start_that_fails_with_what_it_printed() {
    let dir = Dir::new();
    std::fs::write(dir.path().join("fake_codex.flags"), "exit-at-start\n").unwrap();
    let err = start_in(&dir, options(), "d1", false, false).err().expect("a process that is gone cannot be a session");
    // which side notices first (the read finding the end, or the write to the gone process failing) is a race;
    // either way the start fails and says what the process printed
    assert!(err.contains("fake codex: cannot start"), "its own words: {err}");
}

#[test]
fn a_program_that_is_not_there_and_a_folder_that_is_not_there_are_refused_with_the_name_of_what_is_missing() {
    let dir = Dir::new();
    let err = start_in(&dir, CodexOptions { program: dir.path().join("no-such-codex"), ..options() }, "d1", false, false).err().unwrap();
    assert!(err.contains("no-such-codex") && err.contains("not found"), "{err}");
    let gone = Dir::new();
    let path = gone.text();
    drop(gone);
    let events: Events = Arc::new(Mutex::new(Vec::new()));
    let err = CodexFactory::new(options()).start(&StartSpec { session_id: "x".into(), backend: "codex".into(), cwd: path.clone(), resume: false, had_messages: false, agent_id: None, model: None }, sink_of(&events)).err().unwrap();
    assert!(err.contains("does not exist"), "{err}");
    let err = CodexFactory::new(options()).start(&StartSpec { session_id: "x".into(), backend: "claude".into(), cwd: dir.text(), resume: false, had_messages: false, agent_id: None, model: None }, sink_of(&events)).err().unwrap();
    assert!(err.contains("\"claude\""), "a factory starts its own backend only: {err}");
}

// ---- what the process is given -------------------------------------------------------------------------------------

#[test]
fn the_process_is_given_the_codex_folder_and_the_path_and_no_key_or_token_of_the_app() {
    let (backend, _e, dir) = direct();
    let env: Vec<String> = received_key(dir.path(), "env").remove(0).as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_ascii_uppercase()).collect();
    assert!(env.iter().any(|n| n == "CODEX_HOME"), "{env:?}");
    assert!(env.iter().any(|n| n == "PATH"), "{env:?}");
    for name in ["OPENAI_API_KEY", "GITHUB_TOKEN"] {
        assert!(!env.iter().any(|n| n == name), "{name} reached the process: {env:?}");
    }
    backend.stop();
}

#[test]
fn the_owner_s_mcp_servers_are_switched_off_for_the_session_unless_it_is_to_inherit_them() {
    let (backend, _e, dir) = direct();
    let argv = received_key(dir.path(), "argv").remove(0);
    assert_eq!(argv, json!(["app-server", "-c", "mcp_servers.alpha.enabled=false", "-c", "mcp_servers.beta-two.enabled=false"]));
    backend.stop();
    let (backend, _e, dir) = direct_with(CodexOptions { mcp_servers: McpServers::Inherit, ..options() });
    assert_eq!(received_key(dir.path(), "argv").remove(0), json!(["app-server"]));
    backend.stop();
}

// ---- the thread of a session ---------------------------------------------------------------------------------------

#[test]
fn a_session_that_is_resumed_continues_the_thread_the_record_names() {
    let dir = Dir::new();
    let state = dir.path().join("state");
    let with_state = |o: CodexOptions| CodexOptions { state_dir: Some(state.clone()), ..o };
    let (first, first_events) = start_in(&dir, with_state(options()), "s1", false, false).unwrap();
    send_within(&first, "say one").unwrap();
    wait_end(&first_events, 1);
    let thread = received_key(dir.path(), "turn/start")[0]["threadId"].as_str().unwrap().to_string();
    first.stop();
    let (second, second_events) = start_in(&dir, with_state(options()), "s1", true, true).unwrap();
    let resumed = received_key(dir.path(), "thread/resume");
    assert_eq!(resumed.len(), 1, "the record was used");
    assert_eq!(resumed[0]["threadId"], thread.as_str());
    // a resumed thread is held to the same policy, sandbox, model and folder as a new one: not to whatever the owner's configuration says
    let started = &received_key(dir.path(), "thread/start")[0];
    for key in ["approvalPolicy", "sandbox", "model", "cwd"] {
        assert_eq!(resumed[0][key], started[key], "{key} of the resume");
    }
    assert_eq!(resumed[0]["approvalPolicy"], "untrusted");
    assert_eq!(resumed[0]["model"], "fake-default");
    send_within(&second, "say two").unwrap();
    wait_end(&second_events, 1);
    assert_eq!(received_key(dir.path(), "turn/start")[1]["threadId"], thread.as_str(), "the second turn is on the same thread");
    second.stop();
}

#[test]
fn a_conversation_the_host_cannot_find_is_not_replaced_by_an_empty_one() {
    let dir = Dir::new();
    let state = dir.path().join("state");
    let with_state = |o: CodexOptions| CodexOptions { state_dir: Some(state.clone()), ..o };
    // no record at all, and messages were said: the thread is lost
    let err = start_in(&dir, with_state(options()), "s1", true, true).err().expect("a resumed conversation with no thread");
    assert!(err.contains("no record of the Codex thread"), "{err}");
    // a record the server no longer has (its folder of threads is gone), and messages were said
    let (first, _e) = start_in(&dir, with_state(options()), "s1", false, false).unwrap();
    first.stop();
    std::fs::remove_file(dir.path().join(".fake_codex_threads")).unwrap();
    let err = start_in(&dir, with_state(options()), "s1", true, true).err().expect("the server cannot continue it");
    assert!(err.contains("could not continue the conversation"), "{err}");
    assert!(err.contains("no rollout found"), "the server's words: {err}");
}

#[test]
fn a_session_with_nothing_said_gets_a_new_thread_when_its_old_one_is_gone() {
    let dir = Dir::new();
    let state = dir.path().join("state");
    let with_state = |o: CodexOptions| CodexOptions { state_dir: Some(state.clone()), ..o };
    let (first, _e) = start_in(&dir, with_state(options()), "s1", false, false).unwrap();
    first.stop();
    std::fs::remove_file(dir.path().join(".fake_codex_threads")).unwrap();
    let (second, events) = start_in(&dir, with_state(options()), "s1", true, false).unwrap();
    assert_eq!(received_key(dir.path(), "thread/start").len(), 2, "a fresh thread was made");
    send_within(&second, "say fine").unwrap();
    wait_end(&events, 1);
    second.stop();
    // and the record now names the new one
    let record = std::fs::read_to_string(state.join("threads.json")).unwrap();
    let new_thread = received_key(dir.path(), "turn/start")[0]["threadId"].as_str().unwrap().to_string();
    assert!(record.contains(&new_thread), "{record}");
}

#[test]
fn a_record_that_cannot_be_read_stops_a_resume_before_any_process_is_started() {
    let dir = Dir::new();
    let state = dir.path().join("state");
    std::fs::create_dir_all(&state).unwrap();
    std::fs::write(state.join("threads.json"), "{ not json").unwrap();
    let err = start_in(&dir, CodexOptions { state_dir: Some(state), ..options() }, "s1", true, true).err().unwrap();
    assert!(err.contains("not readable"), "{err}");
    assert!(received(dir.path()).is_empty(), "no process was started");
}

// ---- a turn ---------------------------------------------------------------------------------------------------------

#[test]
fn a_turn_that_fails_ends_with_the_words_the_server_gave() {
    let (backend, events, _dir) = direct();
    send_within(&backend, "fail the disk is full").unwrap();
    wait_end(&events, 1);
    assert_eq!(ends(&events)[0], (false, Some("the disk is full".to_string())));
    send_within(&backend, "reject too many requests").unwrap();
    wait_end(&events, 2);
    assert_eq!(ends(&events)[1], (false, Some("too many requests".to_string())), "an error notice before the end does not end the turn twice");
    assert_eq!(ends(&events).len(), 2);
    backend.stop();
}

#[test]
fn lines_that_are_not_messages_are_ignored_and_the_turn_goes_on() {
    let (backend, events, _dir) = direct();
    send_within(&backend, "junk").unwrap();
    wait_end(&events, 1);
    assert_eq!(text_so_far(&events), "after junk ");
    assert_eq!(ends(&events)[0], (true, None));
    assert!(failures(&events).is_empty());
    backend.stop();
}

#[test]
fn an_interrupt_ends_the_turn_and_not_the_session() {
    let (backend, events, dir) = direct();
    assert!(backend.interrupt().is_err(), "nothing runs: there is nothing to interrupt");
    send_within(&backend, "hang").unwrap();
    wait_until("the turn to be under way", WAIT, || text_so_far(&events).contains("working"));
    backend.interrupt().unwrap();
    wait_end(&events, 1);
    let (ok, reason) = ends(&events).remove(0);
    assert!(!ok);
    assert!(reason.unwrap().contains("interrupted"));
    assert_eq!(received_key(dir.path(), "turn/interrupt")[0]["turnId"], "turn-1", "the turn the server named");
    // the session is still there
    send_within(&backend, "say still here").unwrap();
    wait_end(&events, 2);
    assert!(text_so_far(&events).ends_with("still here "));
    assert!(failures(&events).is_empty());
    backend.stop();
}

#[test]
fn an_interrupt_asked_before_the_server_has_named_the_turn_is_sent_when_it_has() {
    let dir = Dir::new();
    std::fs::write(dir.path().join("fake_codex.flags"), "slow-turn-start\n").unwrap();
    let (backend, events) = start_in(&dir, options(), "d1", false, false).unwrap();
    send_within(&backend, "hang").unwrap();
    backend.interrupt().expect("a turn is asked for: the interrupt waits for its id and is not refused");
    wait_end(&events, 1);
    assert!(!ends(&events)[0].0);
    assert_eq!(received_key(dir.path(), "turn/interrupt")[0]["turnId"], "turn-1");
    backend.stop();
}

#[test]
fn a_turn_the_server_will_not_start_ends_with_its_words_and_leaves_the_session_usable() {
    let dir = Dir::new();
    std::fs::write(dir.path().join("fake_codex.flags"), "refuse-turns\n").unwrap();
    let (backend, events) = start_in(&dir, options(), "d1", false, false).unwrap();
    send_within(&backend, "say hi").unwrap();
    wait_end(&events, 1);
    let (ok, reason) = ends(&events).remove(0);
    assert!(!ok);
    let reason = reason.unwrap();
    assert!(reason.contains("would not start the turn") && reason.contains("the thread is busy with another turn"), "{reason}");
    assert!(backend.interrupt().is_err(), "the turn that never started is not one to interrupt");
    std::fs::write(dir.path().join("fake_codex.flags"), "").unwrap();
    send_within(&backend, "say now it works").unwrap();
    wait_end(&events, 2);
    assert_eq!(text_so_far(&events), "now it works ");
    backend.stop();
}

#[test]
fn a_stopped_backend_ends_its_process_and_what_the_process_started_and_refuses_everything_after() {
    let (backend, events, _dir) = direct();
    send_within(&backend, "pid").unwrap();
    wait_until("the process to answer", WAIT, || text_so_far(&events).contains("pid="));
    let pid = pid_in(&text_so_far(&events), "pid=");
    assert!(process_alive(pid));
    send_within(&backend, "child").unwrap();
    wait_until("the child to be said", WAIT, || text_so_far(&events).contains("child="));
    let child = pid_in(&text_so_far(&events), "child=");
    assert!(process_alive(child));
    backend.stop();
    backend.stop();
    wait_gone(pid);
    wait_gone(child);
    assert!(send_within(&backend, "say no").is_err());
    let interrupted = backend.interrupt();
    assert!(interrupted.is_err(), "an interrupt after the stop was accepted: {interrupted:?}");
    assert!(backend.answer_approval("codex-101", true).is_err());
    std::thread::sleep(Duration::from_millis(300));
    assert!(failures(&events).is_empty(), "an end this host asked for is not a failure: {:?}", failures(&events));
}

#[test]
fn a_backend_that_is_dropped_ends_its_process() {
    let (backend, events, _dir) = direct();
    send_within(&backend, "pid").unwrap();
    wait_until("the process to answer", WAIT, || text_so_far(&events).contains("pid="));
    let pid = pid_in(&text_so_far(&events), "pid=");
    drop(backend);
    wait_gone(pid);
}

#[test]
fn a_process_that_ends_without_being_asked_is_a_failure_with_its_exit_and_its_last_words() {
    let (backend, events, _dir) = direct();
    send_within(&backend, "die because of a test").unwrap();
    wait_until("the failure", WAIT, || !failures(&events).is_empty());
    let said = failures(&events).remove(0);
    assert!(said.contains("codex ended without being asked"), "{said}");
    assert!(said.contains("exit code 3"), "{said}");
    assert!(said.contains("dying on purpose: because of a test"), "{said}");
    assert!(send_within(&backend, "say more").is_err(), "a session whose process is gone takes nothing");
    assert_eq!(failures(&events).len(), 1, "said once");
    backend.stop();
}

// ---- approvals -------------------------------------------------------------------------------------------------------

#[test]
fn a_command_is_put_to_the_owner_as_bash_and_a_file_change_as_edit_and_the_answer_reaches_the_server() {
    for (what, tool) in [("Bash", "Bash"), ("Edit", "Edit")] {
        for (allow, decision) in [(true, "accept"), (false, "decline")] {
            let (backend, events, dir) = direct_with(asking());
            send_within(&backend, &format!("ask {what}")).unwrap();
            wait_until("the request", WAIT, || !requests(&events).is_empty());
            assert_eq!(requests(&events), [("codex-101".to_string(), tool.to_string())]);
            assert!(ends(&events).is_empty(), "the turn waits for the owner");
            backend.answer_approval("codex-101", allow).unwrap();
            wait_end(&events, 1);
            assert_eq!(text_so_far(&events), format!("{what} {decision} "), "what the server was told it was answered with");
            assert_eq!(ends(&events)[0], (true, None), "a decline does not end the turn: the model goes on and may say why");
            assert_eq!(received_key(dir.path(), "answer")[0], json!({"decision": decision}));
            backend.stop();
        }
    }
}

#[test]
fn a_request_is_answered_once_and_a_request_that_was_never_made_cannot_be_answered() {
    let (backend, events, _dir) = direct_with(asking());
    send_within(&backend, "ask Bash").unwrap();
    wait_until("the request", WAIT, || requests(&events).len() == 1);
    let err = backend.answer_approval("codex-999", true).unwrap_err();
    assert!(err.contains("codex-999"), "{err}");
    backend.answer_approval("codex-101", true).unwrap();
    let again = backend.answer_approval("codex-101", true).unwrap_err();
    assert!(again.contains("codex-101"), "{again}");
    wait_end(&events, 1);
    backend.stop();
}

#[test]
fn a_second_request_waits_behind_the_first_and_is_put_to_the_owner_when_the_first_is_answered() {
    let (backend, events, _dir) = direct_with(asking());
    send_within(&backend, "twoask").unwrap();
    wait_until("the first request", WAIT, || !requests(&events).is_empty());
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(requests(&events), [("codex-101".to_string(), "Bash".to_string())], "only one at a time is put to the owner (the supervisor's log holds one)");
    let early = backend.answer_approval("codex-102", true).unwrap_err();
    assert!(early.contains("not been put to the owner yet"), "{early}");
    backend.answer_approval("codex-101", true).unwrap();
    wait_until("the second request", WAIT, || requests(&events).len() == 2);
    assert_eq!(requests(&events)[1], ("codex-102".to_string(), "Edit".to_string()));
    backend.answer_approval("codex-102", false).unwrap();
    wait_end(&events, 1);
    assert_eq!(text_so_far(&events), "first accept second decline ");
    backend.stop();
}

#[test]
fn a_request_the_server_takes_back_is_withdrawn_and_cannot_be_answered() {
    let (backend, events, _dir) = direct_with(asking());
    send_within(&backend, "withdraw").unwrap();
    wait_until("the request", WAIT, || !requests(&events).is_empty());
    wait_end(&events, 1);
    assert_eq!(withdrawn(&events), ["codex-101"]);
    assert_eq!(text_so_far(&events), "went on ");
    assert!(backend.answer_approval("codex-101", true).is_err());
    backend.stop();
}

#[test]
fn when_the_server_takes_back_the_request_the_owner_was_asked_the_one_behind_it_is_put_forward() {
    let (backend, events, _dir) = direct_with(asking());
    send_within(&backend, "withdraw2").unwrap();
    wait_until("the first request", WAIT, || requests(&events).len() == 1);
    wait_until("the second request, once the first is taken back", WAIT, || requests(&events).len() == 2);
    assert_eq!(withdrawn(&events), ["codex-101"]);
    assert_eq!(requests(&events)[1], ("codex-102".to_string(), "Edit".to_string()));
    backend.answer_approval("codex-102", true).unwrap();
    wait_end(&events, 1);
    assert_eq!(text_so_far(&events), "second accept ");
    backend.stop();
}

#[test]
fn a_line_over_the_limit_fails_the_session_and_ends_the_process() {
    let (backend, events, _dir) = direct();
    send_within(&backend, "pid").unwrap();
    wait_until("the process to answer", WAIT, || text_so_far(&events).contains("pid="));
    let pid = pid_in(&text_so_far(&events), "pid=");
    send_within(&backend, "huge 17000000").unwrap();
    wait_until("the failure", WAIT, || !failures(&events).is_empty());
    let said = failures(&events).remove(0);
    assert!(said.contains("bytes") && said.contains("16777216"), "{said}");
    wait_gone(pid);
    backend.stop();
}

#[test]
fn a_request_made_after_the_first_was_answered_is_put_to_the_owner_in_its_turn() {
    let (backend, events, _dir) = direct_with(asking());
    send_within(&backend, "askthen Bash").unwrap();
    wait_until("the first request", WAIT, || requests(&events).len() == 1);
    backend.answer_approval("codex-101", true).unwrap();
    wait_until("the second request", WAIT, || requests(&events).len() == 2);
    assert_eq!(requests(&events)[1].0, "codex-102");
    // what was said before the request is delivered before it (the supervisor's log refuses words that come after a request)
    let log = events.lock().unwrap().clone();
    let second = log.iter().rposition(|e| matches!(e, BackendEvent::ApprovalRequested { .. })).unwrap();
    let before: String = log[..second].iter().filter_map(|e| if let BackendEvent::Text(t) = e { Some(t.as_str()) } else { None }).collect();
    assert_eq!(before, "Bash accept ", "{log:?}");
    backend.answer_approval("codex-102", true).unwrap();
    wait_end(&events, 1);
    assert_eq!(text_so_far(&events), "Bash accept second accept ");
    backend.stop();
}

#[test]
fn what_this_backend_does_not_handle_is_declined_in_the_servers_own_shape_and_said_when_the_turn_ends() {
    let cases = [
        ("Perm", json!({"permissions": {}}), "more permissions"),
        ("Input", json!({"answers": {}}), "a question for the person"),
        ("Elicit", json!({"action": "decline"}), "MCP server"),
        ("Legacy", json!({"decision": "denied"}), "execCommandApproval"),
    ];
    for (verb, answer, named) in cases {
        let (backend, events, dir) = direct_with(asking());
        send_within(&backend, &format!("ask {verb}")).unwrap();
        wait_end(&events, 1);
        assert!(requests(&events).is_empty(), "{verb} was put to the owner, who has no way to answer it in the shape it needs");
        assert_eq!(received_key(dir.path(), "answer")[0], answer, "{verb}");
        let (ok, reason) = ends(&events).remove(0);
        assert!(ok, "{verb}: the turn itself went well");
        let reason = reason.unwrap_or_default();
        assert!(reason.contains("declined 1 request(s) it does not handle"), "{verb}: {reason}");
        assert!(reason.contains(named), "{verb}: {reason}");
        backend.stop();
    }
}

#[test]
fn a_method_this_host_does_not_have_is_refused_as_unknown_and_the_server_is_not_left_waiting() {
    let (backend, events, dir) = direct_with(asking());
    send_within(&backend, "ask Unknown").unwrap();
    wait_end(&events, 1);
    let errors = received_key(dir.path(), "error");
    assert_eq!(errors[0]["code"], -32601, "{errors:?}");
    assert!(ends(&events)[0].1.clone().unwrap().contains("something/new"));
    backend.stop();
}

// ---- through the supervisor and the real gate --------------------------------------------------------------------------

struct World {
    // dropped first: the supervisor and its processes before the folders they use
    rig: Rig,
    gate: Arc<Gate>,
    _app: Dir,
}

impl World {
    fn new(profile: Option<ProfileName>) -> World {
        let app = Dir::new();
        if let Some(profile) = profile {
            save(&rules_path(app.path()), &Rules { profile, ..Rules::default() }).unwrap();
        }
        let gate = Arc::new(Gate::new(app.path()));
        let factory: Arc<dyn BackendFactory> = Arc::new(CodexFactory::new(asking()));
        let rig = Rig::with_factory(factory, Some(gate.clone()));
        World { rig, gate, _app: app }
    }

    fn ask(&self, tool: &str) {
        self.rig.ok(json!({"type": "send_message", "session_id": "c1", "from": "owner", "text": format!("ask {tool}")}));
    }
}

#[test]
fn an_interrupt_while_a_request_waits_ends_the_turn_before_the_server_resolves_the_request_and_the_next_request_is_still_put_to_the_owner() {
    // the order the real server (codex-cli 0.154.0) was recorded to use, work order 8d77de87: the interrupt's result, then
    // `turn/completed` (interrupted), and only then `serverRequest/resolved` for the request that waited
    let rig = Rig::with_factory(Arc::new(CodexFactory::new(asking())), None);
    rig.start_as("c1", "codex");
    rig.ok(json!({"type": "send_message", "session_id": "c1", "from": "owner", "text": "ask Bash"}));
    rig.wait_log("c1", "the request", WAIT, |l| count(l, "approval_requested") == 1);
    assert_eq!(rig.state("c1"), Some(SessionState::WaitingApproval));
    rig.ok(json!({"type": "interrupt", "session_id": "c1"}));
    let log = rig.wait_log("c1", "the turn to end", WAIT, |l| count(l, "turn_ended") == 1);
    assert_eq!(types(&log), vec!["session_started", "message_sent", "approval_requested", "interrupted", "turn_ended"], "no withdrawal: the turn ended first");
    assert_eq!(rig.state("c1"), Some(SessionState::Idle));
    // the late `serverRequest/resolved` of the old request must not have left it standing in the way of a new one
    rig.ok(json!({"type": "send_message", "session_id": "c1", "from": "owner", "text": "ask Edit"}));
    let log = rig.wait_log("c1", "the second request", WAIT, |l| count(l, "approval_requested") == 2);
    let request_id = match &log.iter().rev().find(|e| matches!(e.kind, EventKind::ApprovalRequested { .. })).unwrap().kind {
        EventKind::ApprovalRequested { request_id, tool, .. } => {
            assert_eq!(tool, "Edit");
            request_id.clone()
        }
        other => panic!("{other:?}"),
    };
    rig.ok(json!({"type": "answer_approval", "session_id": "c1", "request_id": request_id, "allow": true}));
    let log = rig.wait_log("c1", "the second turn to end", WAIT, |l| count(l, "turn_ended") == 2);
    assert!(words(&log).ends_with("Edit accept "), "{:?}", words(&log));
}

#[test]
fn a_session_of_the_supervisor_can_be_a_codex_session_and_its_words_reach_the_log() {
    let rig = Rig::with_factory(Arc::new(CodexFactory::new(options())), None);
    rig.start_as("c1", "codex");
    assert_eq!(rig.said("c1", "say hello from codex"), "hello from codex ");
    assert_eq!(rig.state("c1"), Some(SessionState::Idle));
    let log = rig.log("c1");
    assert!(log.iter().any(|e| matches!(e.kind, EventKind::TurnEnded { ok: true, .. })));
}

#[test]
fn the_gate_that_denies_edits_refuses_a_codex_file_change_without_asking_anyone() {
    let world = World::new(None); // the Reviewer
    world.rig.start_as("c1", "codex");
    world.ask("Edit");
    let log = world.rig.wait_log("c1", "the turn to end", WAIT, |l| count(l, "turn_ended") >= 1);
    assert_eq!(count(&log, "approval_answered"), 0, "no one was asked");
    assert_eq!(words(&log), "Edit decline ", "the server was told no, in its own words");
    assert!(log.iter().any(|e| matches!(&e.kind, EventKind::ApprovalDecided { allow: false, by, .. } if by == "profile reviewer sets edit_files")));
    assert!(world.gate.status().is_none());
}

#[test]
fn the_gate_that_allows_edits_lets_a_codex_file_change_through_and_asks_the_owner_about_a_command() {
    let world = World::new(Some(ProfileName::Builder));
    world.rig.start_as("c1", "codex");
    world.ask("Edit");
    let log = world.rig.wait_log("c1", "the turn to end", WAIT, |l| count(l, "turn_ended") >= 1);
    assert_eq!(words(&log), "Edit accept ");
    assert!(log.iter().any(|e| matches!(&e.kind, EventKind::ApprovalDecided { allow: true, by, .. } if by == "profile builder sets edit_files")));

    world.ask("Bash");
    world.rig.wait_log("c1", "the request", WAIT, |l| count(l, "approval_requested") == 2);
    assert_eq!(world.rig.state("c1"), Some(SessionState::WaitingApproval));
    // the request id the owner answers is the one this backend made from the server's
    world.rig.ok(json!({"type": "answer_approval", "session_id": "c1", "request_id": "codex-102", "allow": false}));
    let log = world.rig.wait_log("c1", "the second turn to end", WAIT, |l| count(l, "turn_ended") >= 2);
    assert!(words(&log).ends_with("Bash decline "), "{}", words(&log));
}

// ---- what a review of this work found the first tests did not hold -----------------------------------------------------

const KEY: &str = "sk-ant-api03-abcdefghijklmnopqrstuvwx";

fn flags(dir: &Dir, text: &str) {
    std::fs::write(dir.path().join("fake_codex.flags"), text).unwrap();
}

fn with_state(dir: &Dir, options: CodexOptions) -> CodexOptions {
    CodexOptions { state_dir: Some(dir.path().join("state")), ..options }
}

#[test]
fn a_start_that_did_not_ask_to_resume_is_a_new_thread_even_when_the_record_has_an_old_one() {
    let dir = Dir::new();
    let (first, _e) = start_in(&dir, with_state(&dir, options()), "s1", false, false).unwrap();
    first.stop();
    let (second, events) = start_in(&dir, with_state(&dir, options()), "s1", false, false).unwrap();
    assert_eq!(received_key(dir.path(), "thread/start").len(), 2, "a second thread was made");
    assert!(received_key(dir.path(), "thread/resume").is_empty(), "the old one was not taken up");
    send_within(&second, "say new").unwrap();
    wait_end(&events, 1);
    let record = std::fs::read_to_string(dir.path().join("state").join("threads.json")).unwrap();
    let used = received_key(dir.path(), "turn/start")[0]["threadId"].as_str().unwrap().to_string();
    assert!(record.contains(&used), "the record names the thread now in use: {record}");
    second.stop();
}

#[test]
fn a_resumed_session_with_nothing_said_and_no_record_starts_a_new_thread_and_is_not_refused() {
    let dir = Dir::new();
    let (backend, events) = start_in(&dir, with_state(&dir, options()), "s1", true, false).unwrap();
    send_within(&backend, "say fine").unwrap();
    wait_end(&events, 1);
    assert_eq!(received_key(dir.path(), "thread/start").len(), 1);
    backend.stop();
}

#[test]
fn a_thread_record_that_cannot_be_written_is_a_start_that_fails() {
    let dir = Dir::new();
    std::fs::write(dir.path().join("state"), "a file where the folder of the record should be").unwrap();
    let err = start_in(&dir, with_state(&dir, options()), "s1", false, false).err().expect("a session that could not be recorded cannot be resumed later");
    assert!(err.contains("thread record"), "{err}");
}

#[test]
fn what_the_process_and_the_server_say_in_a_failure_is_shown_with_a_key_in_it_masked() {
    // the process's own last words
    let (backend, events, _dir) = direct();
    send_within(&backend, &format!("die {KEY}")).unwrap();
    wait_until("the failure", WAIT, || !failures(&events).is_empty());
    let said = failures(&events).remove(0);
    assert!(said.contains("dying on purpose") && said.contains("[redacted]") && !said.contains(KEY), "{said}");
    backend.stop();
    // a turn that fails, in the server's words
    let (backend, events, _dir) = direct();
    send_within(&backend, &format!("fail the key {KEY} is wrong")).unwrap();
    wait_end(&events, 1);
    let reason = ends(&events)[0].1.clone().unwrap();
    assert!(reason.contains("[redacted]") && !reason.contains(KEY), "{reason}");
    backend.stop();
    // a turn the server will not start
    let dir = Dir::new();
    flags(&dir, "refuse-turns-key\n");
    let (backend, events) = start_in(&dir, options(), "d1", false, false).unwrap();
    send_within(&backend, "say hi").unwrap();
    wait_end(&events, 1);
    let reason = ends(&events)[0].1.clone().unwrap();
    assert!(reason.contains("[redacted]") && !reason.contains(KEY), "{reason}");
    backend.stop();
    // a start the server refuses
    let dir = Dir::new();
    std::fs::create_dir_all(dir.path().join("state")).unwrap();
    std::fs::write(dir.path().join("state").join("threads.json"), format!("{{\"s1\": \"{KEY}\"}}")).unwrap();
    let err = start_in(&dir, with_state(&dir, options()), "s1", true, true).err().unwrap();
    assert!(err.contains("no rollout found") && err.contains("[redacted]") && !err.contains(KEY), "{err}");
}

#[test]
fn the_words_a_dying_process_leaves_are_the_end_of_its_stderr_and_are_bounded() {
    let (backend, events, _dir) = direct();
    send_within(&backend, "noisy").unwrap();
    wait_until("the failure", WAIT, || !failures(&events).is_empty());
    let said = failures(&events).remove(0);
    assert!(said.contains("exit code 4") && said.contains("the reason is at the end"), "{said}");
    assert!(said.len() < 3700, "{} bytes: the end of stderr that is kept is 3,500 bytes and the words before it", said.len());
    assert!(!said.contains("noise line 0 "), "the start of a long stderr is not what is kept");
    backend.stop();
}

#[test]
fn what_a_process_said_before_it_died_is_delivered_before_the_failure_and_a_last_line_with_no_end_is_not_lost() {
    let (backend, events, _dir) = direct();
    send_within(&backend, "saydie").unwrap();
    wait_until("the failure", WAIT, || !failures(&events).is_empty());
    let log = events.lock().unwrap().clone();
    let failed_at = log.iter().position(|e| matches!(e, BackendEvent::Failed(_))).unwrap();
    let before: String = log[..failed_at].iter().filter_map(|e| if let BackendEvent::Text(t) = e { Some(t.as_str()) } else { None }).collect();
    assert_eq!(before, "last words before dying ", "{log:?}");
    backend.stop();

    let (backend, events, _dir) = direct();
    send_within(&backend, "nonl").unwrap();
    wait_until("the failure", WAIT, || !failures(&events).is_empty());
    assert_eq!(text_so_far(&events), "unfinished line", "a last line with no line end is a line");
    backend.stop();
}

#[test]
fn words_that_came_before_a_line_too_long_are_delivered_before_the_failure_it_causes() {
    let (backend, events, _dir) = direct();
    send_within(&backend, "sayhuge").unwrap();
    wait_until("the failure", WAIT, || !failures(&events).is_empty());
    let log = events.lock().unwrap().clone();
    let failed_at = log.iter().position(|e| matches!(e, BackendEvent::Failed(_))).unwrap();
    let before: String = log[..failed_at].iter().filter_map(|e| if let BackendEvent::Text(t) = e { Some(t.as_str()) } else { None }).collect();
    assert_eq!(before, "before the huge line ", "{log:?}");
    assert_eq!(log.len(), failed_at + 1, "nothing is said after the failure: {log:?}");
    backend.stop();
}

#[test]
fn a_stop_that_comes_while_words_are_held_back_lets_none_of_them_out_afterwards() {
    // the batching window is 50 ms and a stop lands in it only some of the time: tried again and again
    for _ in 0..12 {
        let (backend, events, _dir) = direct();
        send_within(&backend, "hangwords").unwrap();
        wait_until("the first word", WAIT, || !text_so_far(&events).is_empty());
        backend.stop();
        let seen = events.lock().unwrap().len();
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(events.lock().unwrap().len(), seen, "{:?}", events.lock().unwrap());
    }
}

#[test]
fn a_backend_that_was_stopped_says_nothing_more_whatever_the_process_was_doing() {
    let (backend, events, _dir) = direct();
    send_within(&backend, "hang").unwrap();
    wait_until("the turn to be under way", WAIT, || text_so_far(&events).contains("working"));
    backend.stop();
    let seen = events.lock().unwrap().len();
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(events.lock().unwrap().len(), seen, "{:?}", events.lock().unwrap());
}

#[test]
fn a_request_left_unanswered_when_its_turn_ends_does_not_block_the_next_turn_s_requests() {
    let (backend, events, _dir) = direct_with(asking());
    send_within(&backend, "abandon").unwrap();
    wait_until("the first request", WAIT, || requests(&events).len() == 1);
    wait_end(&events, 1);
    // (the next turn is asked about before the old request is touched: answering it would clear what is being tested)
    send_within(&backend, "ask Bash").unwrap();
    wait_until("the next turn's request", WAIT, || requests(&events).len() == 2);
    assert_eq!(requests(&events)[1].0, "codex-102", "put to the owner at once, not queued behind a request of a turn that is over");
    assert!(backend.answer_approval("codex-101", true).is_err(), "the request of the turn that ended is not waiting");
    backend.answer_approval("codex-102", true).unwrap();
    wait_end(&events, 2);
    assert!(text_so_far(&events).ends_with("Bash accept "));
    backend.stop();
}

#[test]
fn three_requests_are_put_to_the_owner_in_the_order_the_server_made_them() {
    let (backend, events, _dir) = direct_with(asking());
    send_within(&backend, "threeask").unwrap();
    wait_until("the first request", WAIT, || requests(&events).len() == 1);
    for (n, (id, tool)) in [("codex-101", "Bash"), ("codex-102", "Edit"), ("codex-103", "Bash")].into_iter().enumerate() {
        wait_until("the next request", WAIT, || requests(&events).len() == n + 1);
        assert_eq!(requests(&events)[n], (id.to_string(), tool.to_string()));
        backend.answer_approval(id, n != 1).unwrap();
    }
    wait_end(&events, 1);
    assert_eq!(text_so_far(&events), "accept and decline and accept ");
    backend.stop();
}

#[test]
fn a_request_taken_back_while_it_waits_is_never_put_to_the_owner() {
    let (backend, events, _dir) = direct_with(asking());
    send_within(&backend, "threewithdraw").unwrap();
    wait_until("the first request", WAIT, || requests(&events).len() == 1);
    std::thread::sleep(Duration::from_millis(600));
    backend.answer_approval("codex-101", true).unwrap();
    wait_until("the third request", WAIT, || requests(&events).len() == 2);
    assert_eq!(requests(&events)[1].0, "codex-103", "the second was taken back and is not asked about");
    assert!(withdrawn(&events).is_empty(), "nothing was said to the owner of a request they were never shown");
    backend.answer_approval("codex-103", true).unwrap();
    wait_end(&events, 1);
    assert_eq!(text_so_far(&events), "accept and accept ");
    backend.stop();
}

#[test]
fn a_server_whose_request_ids_are_text_is_answered_by_its_own_id() {
    let dir = Dir::new();
    flags(&dir, "string-ids\n");
    let (backend, events) = start_in(&dir, asking(), "d1", false, false).unwrap();
    send_within(&backend, "ask Bash").unwrap();
    wait_until("the request", WAIT, || requests(&events).len() == 1);
    assert_eq!(requests(&events)[0].0, "codex-srv-101");
    backend.answer_approval("codex-srv-101", true).unwrap();
    wait_end(&events, 1);
    assert_eq!(text_so_far(&events), "Bash accept ", "the server was answered under its own id");
    send_within(&backend, "withdraw").unwrap();
    wait_until("the second request", WAIT, || requests(&events).len() == 2);
    wait_end(&events, 2);
    assert_eq!(withdrawn(&events), ["codex-srv-102"], "a text id is taken back by that text");
    backend.stop();
}

#[test]
fn a_request_that_is_declined_and_a_turn_that_fails_both_say_why_when_the_turn_ends() {
    let (backend, events, _dir) = direct_with(asking());
    send_within(&backend, "askfail the model could not go on").unwrap();
    wait_end(&events, 1);
    let (ok, reason) = ends(&events).remove(0);
    let reason = reason.unwrap();
    assert!(!ok);
    assert!(reason.contains("the model could not go on") && reason.contains("declined 1 request(s) it does not handle"), "{reason}");
    backend.stop();
}

#[test]
fn a_start_is_given_up_when_the_server_does_not_answer_in_time() {
    let dir = Dir::new();
    flags(&dir, "hang-at-start\n");
    let started = std::time::Instant::now();
    let err = start_in(&dir, CodexOptions { handshake_timeout: Duration::from_millis(600), ..options() }, "d1", false, false).err().unwrap();
    assert!(err.contains("did not answer `initialize`"), "{err}");
    assert!(started.elapsed() < Duration::from_secs(15), "the limit is the one in the options");
    // and the process that did not answer is not left running
    let pid = received_key(dir.path(), "pid").first().map(|v| v.as_u64().unwrap()).or_else(|| received(dir.path()).first().and_then(|v| v["pid"].as_u64())).unwrap() as u32;
    wait_gone(pid);
}

#[test]
fn a_line_too_long_at_start_fails_the_start_and_a_stray_answer_is_not_taken_for_the_awaited_one() {
    let dir = Dir::new();
    flags(&dir, "huge-initialize\n");
    let err = start_in(&dir, options(), "d1", false, false).err().unwrap();
    assert!(err.contains("16777216"), "{err}");

    let dir = Dir::new();
    flags(&dir, "stray-response\n");
    let (backend, events) = start_in(&dir, options(), "d1", false, false).unwrap();
    send_within(&backend, "say hi").unwrap();
    wait_end(&events, 1);
    assert_ne!(received_key(dir.path(), "turn/start")[0]["threadId"], "stray-thread", "an answer with an id nobody asked under is not the thread");
    backend.stop();
}

#[test]
fn what_the_server_says_while_the_session_starts_is_not_lost_and_a_thread_with_no_id_is_a_start_that_fails() {
    let dir = Dir::new();
    flags(&dir, "early-text\n");
    let (backend, events) = start_in(&dir, options(), "d1", false, false).unwrap();
    wait_until("the early words", WAIT, || text_so_far(&events).contains("early words"));
    backend.stop();

    let dir = Dir::new();
    flags(&dir, "no-thread-id\n");
    let err = start_in(&dir, options(), "d1", false, false).err().unwrap();
    assert!(err.contains("without a thread id"), "{err}");
}

#[test]
fn a_server_that_is_not_greeted_first_refuses_everything_and_the_start_says_so() {
    // the stand-in refuses every request before `initialize` and `initialized`, as the protocol says a server does: a start
    // that went on without them would be refused at the first call; this holds that the backend sends both, and in order
    let (backend, _events, dir) = direct();
    let log = received(dir.path());
    assert!(log.iter().any(|v| v.get("thread/start").is_some()), "the thread was started: {log:?}");
    backend.stop();
}

#[test]
fn a_process_that_ends_at_start_is_a_start_that_fails_with_what_it_printed_whichever_side_notices_first() {
    // twenty tries: the write of `initialize` to a process that has gone can fail before its words are read
    for _ in 0..20 {
        let dir = Dir::new();
        flags(&dir, "exit-at-start\n");
        let err = start_in(&dir, options(), "d1", false, false).err().unwrap();
        assert!(err.contains("fake codex: cannot start"), "{err}");
    }
}

// ---- a session with no sandbox, and an allowed command that never ends (work order 76d12400, ADR 0020 finding 13) ------------

fn full_access() -> CodexOptions {
    CodexOptions { sandbox: Sandbox::FullAccess, ..asking() }
}

#[test]
fn a_session_started_with_full_access_has_no_sandbox_on_its_thread_new_or_resumed_and_the_others_keep_theirs() {
    let dir = Dir::new();
    let state = dir.path().join("state");
    let with_state = |o: CodexOptions| CodexOptions { state_dir: Some(state.clone()), ..o };
    let (first, first_events) = start_in(&dir, with_state(full_access()), "s1", false, false).unwrap();
    send_within(&first, "say one").unwrap();
    wait_end(&first_events, 1);
    first.stop();
    let (second, _events) = start_in(&dir, with_state(full_access()), "s1", true, true).unwrap();
    second.stop();
    let started = &received_key(dir.path(), "thread/start")[0];
    let resumed = &received_key(dir.path(), "thread/resume")[0];
    for thread in [started, resumed] {
        assert_eq!((thread["sandbox"].as_str(), thread["approvalPolicy"].as_str()), (Some("danger-full-access"), Some("untrusted")), "still the policy that asks the host, with nothing around a command");
    }
    // the default and the plain `asking` options are the read-only sandbox, as before
    assert_eq!(CodexOptions::default().sandbox, Sandbox::ReadOnly);
    let (backend, _e, other) = direct_with(asking());
    assert_eq!(received_key(other.path(), "thread/start")[0]["sandbox"], "read-only");
    backend.stop();
}

#[test]
fn full_access_without_asking_the_owner_is_refused_before_any_process_is_started() {
    let dir = Dir::new();
    let err = start_in(&dir, CodexOptions { sandbox: Sandbox::FullAccess, approvals: Approvals::Refuse, ..options() }, "r1", false, false).err().expect("refused");
    assert!(err.contains("no sandbox") && err.contains("asked about approvals") && err.contains("`never`"), "{err}");
    assert!(received(dir.path()).is_empty(), "no process was started: {:?}", received(dir.path()));
}

#[test]
fn a_gate_that_is_told_what_it_cannot_see_is_told_that_a_session_without_a_sandbox_has_only_its_answer_in_front_of_a_command() {
    let plain = CodexFactory::new(asking()).gate_limits();
    let open = CodexFactory::new(full_access()).gate_limits();
    assert_eq!(plain.len(), 1);
    assert_eq!(open.len(), 2);
    assert!(open[1].why.contains("no sandbox") && open[1].why.contains("own rights"), "{}", open[1].why);
}

/// A session (one rig, so one thread) in which each of `turns` is a `runs ...` story of the stand-in and the owner answers every
/// request of it with `allow`: how each turn ended.
fn story_turns(turns: &[&str], allow: bool) -> Vec<(bool, Option<String>)> {
    let rig = Rig::with_factory(Arc::new(CodexFactory::new(asking())), None);
    rig.start_as("c1", "codex");
    let mut ends = Vec::new();
    for story in turns {
        let from = rig.log("c1").len();
        rig.ok(json!({"type": "send_message", "session_id": "c1", "from": "owner", "text": *story}));
        let mut answered = 0;
        loop {
            let log = rig.wait_log("c1", "a request or the end of the turn", WAIT, |l| count(&l[from..], "turn_ended") == 1 || count(&l[from..], "approval_requested") > answered);
            let turn = &log[from..];
            if count(turn, "turn_ended") == 1 {
                ends.push(turn_end_of(turn));
                break;
            }
            let request_id = turn.iter().filter_map(|e| if let EventKind::ApprovalRequested { request_id, .. } = &e.kind { Some(request_id.clone()) } else { None }).nth(answered).unwrap();
            rig.ok(json!({"type": "answer_approval", "session_id": "c1", "request_id": request_id, "allow": allow}));
            answered += 1;
        }
    }
    ends
}

fn turn_end_of(log: &[dream_command_lib::supervisor::protocol::Event]) -> (bool, Option<String>) {
    match &log.iter().rev().find(|e| matches!(e.kind, EventKind::TurnEnded { .. })).expect("the turn ended").kind {
        EventKind::TurnEnded { ok, reason } => (*ok, reason.clone()),
        other => panic!("{other:?}"),
    }
}

fn the_turn(story: &str, allow: bool) -> (bool, Option<String>) {
    story_turns(&[story], allow).remove(0)
}

#[test]
fn an_allowed_command_that_never_reports_its_end_makes_the_turn_a_failure_that_says_so_and_one_that_ends_or_was_declined_does_not() {
    let (ok, reason) = the_turn("runs hangs", true);
    assert!(!ok, "the turn did not go well: the command the owner allowed may not have run");
    let reason = reason.expect("the words say why");
    assert!(reason.contains("never reported its end") && reason.contains("may not have run"), "{reason}");
    assert_eq!(the_turn("runs ends", true), (true, None), "an allowed command that ended is a turn that went well");
    assert_eq!(the_turn("runs hangs", false), (true, None), "a declined command ends declined, and that is not a failure");
    // an item the owner declined is not counted even when the server never ends it; one the owner allowed is, when it never ends
    assert_eq!(the_turn("runs quiet", false), (true, None), "a decline is not an allow, whether or not the server ends the item");
    assert!(!the_turn("runs quiet", true).0, "an allow whose item never ends is reported");
    // a command that ended with the status failed has ended: what it did is the agent's to say
    assert_eq!(the_turn("runs failed", true), (true, None));
}

#[test]
fn an_allowed_file_change_that_never_reports_its_end_is_reported_like_a_command() {
    let (ok, reason) = the_turn("runs hangs edit", true);
    assert!(!ok && reason.as_deref().is_some_and(|r| r.contains("never reported its end")), "{ok} {reason:?}");
    assert_eq!(the_turn("runs ends edit", true), (true, None));
    assert_eq!(the_turn("runs hangs edit", false), (true, None));
}

#[test]
fn two_allowed_items_that_never_report_their_end_are_counted_in_the_words() {
    let (ok, reason) = the_turn("runs hangs twice", true);
    assert!(!ok);
    let reason = reason.unwrap();
    assert!(reason.contains("2 items") && reason.contains("never reported their end"), "{reason}");
}

#[test]
fn what_one_turn_left_unfinished_is_not_held_against_the_next_turn_of_the_session() {
    let ends = story_turns(&["runs hangs", "runs ends", "say hello"], true);
    assert!(!ends[0].0, "the first turn is the one that is reported");
    assert_eq!(ends[1], (true, None), "the next turn, with a command of its own that ended");
    assert_eq!(ends[2], (true, None), "and the one after it, with no command at all");
}

#[test]
fn a_session_started_on_a_model_asks_the_server_for_it_before_the_factorys_own() {
    let model_asked = |factory: Option<&str>, session: Option<&str>| -> String {
        let dir = Dir::new();
        let events: Events = Arc::new(Mutex::new(Vec::new()));
        let options = CodexOptions { model: factory.map(str::to_string), ..options() };
        let start = StartSpec { model: session.map(str::to_string), ..spec("d1", &dir, false, false) };
        let backend = CodexFactory::new(options).start(&start, sink_of(&events)).unwrap_or_else(|e| panic!("did not start: {e}"));
        let asked = received_key(dir.path(), "thread/start")[0]["model"].as_str().unwrap().to_string();
        backend.stop();
        asked
    };
    assert_eq!(model_asked(None, Some("agents-model")), "agents-model");
    assert_eq!(model_asked(Some("factory-model"), Some("agents-model")), "agents-model", "the session's model wins over the factory's");
    assert_eq!(model_asked(Some("factory-model"), None), "factory-model");
    assert_eq!(model_asked(None, None), "fake-default", "neither: the account's default from model/list");
    // a name with marks, capitals and the longest length is asked for as it is
    for model in ["gpt-5[1m]", "a.b_c:d[1m]/x", "GPT-5-Codex", &format!("{}abcdefgh", "a.b_c:d[1m]/".repeat(10))] {
        assert_eq!(model_asked(None, Some(model)), model);
    }
}

#[test]
fn a_session_started_on_a_model_with_marks_is_resumed_on_exactly_that_model() {
    for model in ["gpt-5[1m]", "a.b_c:d[1m]/x", "GPT-5-Codex", &format!("{}abcdefgh", "a.b_c:d[1m]/".repeat(10))] {
        let dir = Dir::new();
        let state = dir.path().join("state");
        let options = CodexOptions { state_dir: Some(state.clone()), ..options() };
        let with_model = |resume: bool| StartSpec { model: Some(model.to_string()), ..spec("s1", &dir, resume, resume) };
        let events: Events = Arc::new(Mutex::new(Vec::new()));
        let first = CodexFactory::new(options.clone()).start(&with_model(false), sink_of(&events)).unwrap_or_else(|e| panic!("did not start: {e}"));
        send_within(&first, "say one").unwrap();
        wait_end(&events, 1);
        first.stop();
        let second_events: Events = Arc::new(Mutex::new(Vec::new()));
        let second = CodexFactory::new(options).start(&with_model(true), sink_of(&second_events)).unwrap_or_else(|e| panic!("did not resume: {e}"));
        second.stop();
        assert_eq!(received_key(dir.path(), "thread/start")[0]["model"], model, "the start");
        assert_eq!(received_key(dir.path(), "thread/resume")[0]["model"], model, "the resume");
    }
}
