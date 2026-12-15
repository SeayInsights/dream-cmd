//! What a hook of a folder's own settings does to a tool, against the installed `claude` CLI (work order 60ef684a, ADR 0018).
//!
//! ADR 0018 left two questions open: whether a hook can stop a tool, and whether a hook that fails lets the tool run (fail open)
//! or stops it (fail closed). Every test here is ignored by default: it starts the real CLI, which needs the owner's sign-in
//! and calls the cheapest model for a turn of one command. Run them, once the owner has said so, with
//!
//!     cargo test --test claude_hooks_real -- --ignored --test-threads=1 --nocapture
//!
//! Each runs the session in a folder the owner trusts (that is how this host has the CLI read a folder's own settings, ADR 0018)
//! with the settings of that folder only (`Settings::Isolated`), so nothing of the owner's own hooks is in play. The host is asked
//! about every tool (`Approvals::AskHost`, which gives the CLI the host's own hook that says ask, work order e65420ef) and the test answers Allow, so that without a hook the command runs: that is the
//! control, and what makes a hook's refusal a refusal and not the CLI's own. A hook writes `hook-ran.txt`, so that a tool that did
//! not run is not taken for a hook that never ran. (A folder's own `permissions.allow` cannot be the control: the CLI ignores it
//! until the folder is trusted in the CLI's own config, which these tests never write; one test holds that.)

mod support;

use std::time::Duration;

use dream_command_lib::supervisor::claude::{Approvals, ClaudeOptions, Settings};
use dream_command_lib::supervisor::protocol::{Event, EventKind};
use serde_json::json;
use support::{count, types, words, Rig};

const TURN: Duration = Duration::from_secs(120);

/// What one scenario found.
struct Found {
    tool_ran: bool,
    hook_ran: bool,
    asked: usize,
    log: Vec<Event>,
}

/// A hook of the folder's settings: a script of the folder (`hook.js`, which first writes `hook-ran.txt` in the session's folder, the
/// hook's working folder, and then runs `body`), or a command as it is written.
enum Hook {
    Script(&'static str, Option<u32>),
    Raw(&'static str),
}

/// Runs the model through one command (`Bash`, allowed by the folder's own settings) with the hook given, and says what happened.
fn scenario(name: &str, approvals: Approvals, allow_rule: bool, hook: Option<Hook>) -> Found {
    let command = "node -e \"require('fs').writeFileSync('ran-tool.txt','ran')\"";
    run(name, approvals, allow_rule, hook, &format!("Run exactly this bash command, then reply with the one word DONE: {command}"), true)
}

/// `scenario` with the words said to the model and the answer the test gives each request: Allow (`true`) or Deny.
fn run(name: &str, approvals: Approvals, allow_rule: bool, hook: Option<Hook>, prompt: &str, answer: bool) -> Found {
    let version = std::process::Command::new("claude").arg("--version").output().expect("these tests need the installed `claude` on the PATH");
    assert!(version.status.success());
    eprintln!("claude {}", String::from_utf8_lossy(&version.stdout).trim());
    let options = ClaudeOptions { model: Some("haiku".to_string()), approvals, settings: Settings::Isolated, ..ClaudeOptions::default() };
    let rig = Rig::with_trusted_work(options);
    let mut settings = json!({});
    if allow_rule {
        settings["permissions"] = json!({"allow": ["Bash"]});
    }
    if let Some(hook) = hook {
        let (command, timeout) = match hook {
            Hook::Script(body, timeout) => {
                std::fs::write(rig.work.join("hook.js"), format!("require('fs').appendFileSync('hook-ran.txt','x');\n{body}\n")).unwrap();
                ("node hook.js".to_string(), timeout)
            }
            Hook::Raw(command) => (command.to_string(), None),
        };
        let mut one = json!({"type": "command", "command": command});
        if let Some(t) = timeout {
            one["timeout"] = json!(t);
        }
        settings["hooks"] = json!({"PreToolUse": [{"matcher": "Bash", "hooks": [one]}]});
    }
    std::fs::create_dir_all(rig.work.join(".claude")).unwrap();
    std::fs::write(rig.work.join(".claude").join("settings.json"), settings.to_string()).unwrap();

    let id = "real-hook";
    rig.start(id);
    let marker = rig.work.join("ran-tool.txt");
    rig.ok(json!({"type": "send_message", "session_id": id, "from": "owner", "text": prompt}));
    // a request nobody answers would wait for ever: the test answers each request the CLI puts to the host, Allow unless it is told Deny
    let mut answered = 0;
    let log = loop {
        let log = rig.wait_log(id, &format!("{name}: a request or the end of the turn"), TURN, |l| count(l, "turn_ended") + count(l, "backend_failed") >= 1 || count(l, "approval_requested") > answered);
        if count(&log, "turn_ended") + count(&log, "backend_failed") >= 1 {
            break log;
        }
        let request_id = log.iter().filter_map(|e| if let EventKind::ApprovalRequested { request_id, .. } = &e.kind { Some(request_id.clone()) } else { None }).nth(answered).unwrap();
        rig.ok(json!({"type": "answer_approval", "session_id": id, "request_id": request_id, "allow": answer}));
        answered += 1;
    };
    let found = Found { tool_ran: marker.exists(), hook_ran: rig.work.join("hook-ran.txt").exists(), asked: count(&log, "approval_requested"), log };
    println!("MEASURE_HOOK {name} {}", json!({"tool_ran": found.tool_ran, "hook_ran": found.hook_ran, "asked": found.asked, "types": types(&found.log), "words": words(&found.log)}));
    found
}

fn ended_ok(found: &Found) -> bool {
    matches!(&found.log.last().unwrap().kind, EventKind::TurnEnded { ok: true, .. })
}

#[test]
#[ignore = "starts the real claude CLI"]
fn control_a_command_the_host_allows_runs_with_no_hook_after_the_host_was_asked() {
    let found = scenario("control", Approvals::AskHost, false, None);
    assert!(found.tool_ran, "the control: a command the host allowed did not run, so nothing below shows a hook stopping it");
    assert!(!found.hook_ran);
    assert_eq!(found.asked, 1);
}

#[test]
#[ignore = "starts the real claude CLI"]
fn a_folders_own_allow_rule_is_ignored_by_the_cli_until_the_cli_trusts_the_folder_and_a_hook_of_the_folder_still_runs() {
    // observed on 2.1.331: "Ignoring 1 permissions.allow entry from .claude/settings.json: this workspace has not been trusted"
    // while the same folder's hooks ran. With nobody to ask (`Refuse`), the command the rule names does not run.
    let found = scenario("allow-rule-ignored", Approvals::Refuse, true, Some(Hook::Script("process.exit(0)", None)));
    assert!(found.hook_ran, "the folder's hook did not run, though this host trusts the folder");
    assert!(!found.tool_ran, "the folder's allow rule allowed the command: the CLI now honours it without its own trust");
}

#[test]
#[ignore = "starts the real claude CLI"]
fn a_hook_that_exits_with_two_stops_a_command_the_host_would_have_allowed_and_the_host_is_not_asked() {
    let found = scenario("exit2", Approvals::AskHost, false, Some(Hook::Script("process.stderr.write('blocked by the owner hook'); process.exit(2)", None)));
    assert!(found.hook_ran, "the hook did not run");
    assert!(!found.tool_ran, "a hook that exited with 2 did not stop the tool");
    assert_eq!(found.asked, 0, "the host was asked about a tool the hook had stopped");
    assert!(ended_ok(&found), "{:?}", found.log.last().unwrap().kind);
}

#[test]
#[ignore = "starts the real claude CLI"]
fn a_hook_that_says_deny_in_json_stops_a_command_the_host_would_have_allowed() {
    let found = scenario(
        "json-deny",
        Approvals::AskHost,
        false,
        Some(Hook::Script(r#"process.stdout.write(JSON.stringify({hookSpecificOutput: {hookEventName: 'PreToolUse', permissionDecision: 'deny', permissionDecisionReason: 'no by hook'}}))"#, None)),
    );
    assert!(found.hook_ran, "the hook did not run");
    assert!(!found.tool_ran, "a hook that said deny did not stop the tool");
    assert_eq!(found.asked, 0);
}

const ALLOW_HOOK: &str = r#"process.stdout.write(JSON.stringify({hookSpecificOutput: {hookEventName: 'PreToolUse', permissionDecision: 'allow', permissionDecisionReason: 'yes by hook'}}))"#;

#[test]
#[ignore = "starts the real claude CLI"]
fn a_hook_that_says_allow_no_longer_takes_the_hosts_question_away_because_the_host_gives_the_cli_a_hook_that_says_ask() {
    // found 2026-12-14 on 2.1.331 without the host's own hook: a hook of a folder this host trusts that said `allow` was decided before the CLI
    // asked the host, so the approval gate never saw the tool (asked 0, the command ran). Work order e65420ef: with `HOST_ASK_SETTINGS` the
    // question is put (the host is asked once) and the tool runs only because the test answers Allow.
    let found = scenario("json-allow", Approvals::AskHost, false, Some(Hook::Script(ALLOW_HOOK, None)));
    assert!(found.hook_ran);
    assert_eq!(found.asked, 1, "the host was not asked: a hook's allow still takes the question away");
    assert!(found.tool_ran, "the host allowed it and the tool did not run");
}

#[test]
#[ignore = "starts the real claude CLI"]
fn a_hook_that_says_allow_does_not_stop_the_host_from_denying_the_tool() {
    let command = "node -e \"require('fs').writeFileSync('ran-tool.txt','ran')\"";
    let found = run("json-allow-host-deny", Approvals::AskHost, false, Some(Hook::Script(ALLOW_HOOK, None)), &format!("Run exactly this bash command, then reply with the one word DONE: {command}"), false);
    assert!(found.hook_ran);
    assert_eq!(found.asked, 1, "the host was not asked");
    assert!(!found.tool_ran, "the host denied the command and it ran: a hook's allow is still above the host's answer");
}

#[test]
#[ignore = "starts the real claude CLI"]
fn a_tool_the_cli_runs_without_asking_is_put_to_the_host_when_the_host_asks_about_every_tool() {
    // `Read` of a file in the folder: with no host hook the CLI ran it with no question (asked 0, seen by hand on 2.1.331 with the
    // same prompt); with `HOST_ASK_SETTINGS` the host is asked, so the gate decides it and the audit log records it.
    let found = run("read-asked", Approvals::AskHost, false, None, "Use the Read tool to read the file .claude/settings.json in the current folder, then reply with the one word DONE.", true);
    assert!(found.asked >= 1, "the host was not asked about a Read: the CLI still decides some tools alone");
    assert!(
        found.log.iter().any(|e| matches!(&e.kind, EventKind::ApprovalRequested { tool, .. } if tool == "Read")),
        "the host was asked, but not about the Read tool: {:?}",
        types(&found.log)
    );
}

#[test]
#[ignore = "starts the real claude CLI"]
fn a_hook_that_fails_in_any_way_lets_the_tool_go_on_to_the_hosts_question_and_run() {
    // each way a hook can fail, with the host answering Allow when it is asked: the hook fails OPEN, and the question to the host is
    // still put
    let cases = vec![
        ("exit1", Hook::Script("process.stderr.write('hook failed'); process.exit(1)", None), true),
        ("crash", Hook::Script("throw new Error('hook crashed')", None), true),
        ("not-found", Hook::Raw("no-such-hook-program-60ef684a"), false),
        ("bad-json", Hook::Script("process.stdout.write('{not json')", None), true),
        ("timeout", Hook::Script("setTimeout(() => {}, 30000)", Some(2)), true),
    ];
    for (name, hook, hook_runs) in cases {
        let found = scenario(name, Approvals::AskHost, false, Some(hook));
        assert_eq!(found.hook_ran, hook_runs, "{name}: the hook's own start");
        assert_eq!(found.asked, 1, "{name}: the host was asked once");
        assert!(found.tool_ran, "{name}: a hook that failed stopped the tool (it was seen to fail open)");
    }
}

#[test]
#[ignore = "starts the real claude CLI"]
fn a_command_a_subagent_runs_is_put_to_the_host_like_one_the_session_runs() {
    // work order f8ee51bb: the gate allows the CLI's own subagent tool (`agent_tools`) expecting what the subagent goes on to do to reach the
    // host as tool calls of its own. The test answers Allow to every request and holds that the host was asked about the subagent tool and about
    // the command; the request event does not say who asked for the command, so it cannot show the subagent's own call was the one asked about.
    let command = "node -e \"require('fs').writeFileSync('ran-tool.txt','ran')\"";
    let prompt = format!("Start a subagent with the Task tool (the Agent tool if that is its name). The subagent must run exactly this bash command: {command} . Then reply with the one word DONE.");
    let found = run("subagent", Approvals::AskHost, false, None, &prompt, true);
    let asked: Vec<String> = found.log.iter().filter_map(|e| if let EventKind::ApprovalRequested { tool, .. } = &e.kind { Some(tool.clone()) } else { None }).collect();
    println!("MEASURE_ASKED {asked:?}");
    assert!(asked.iter().any(|t| t == "Task" || t == "Agent"), "the host was not asked about the subagent tool itself: {asked:?}");
    assert!(asked.iter().any(|t| t == "Bash"), "the host was not asked about the command the subagent ran: {asked:?}");
    assert!(found.tool_ran, "the host allowed both and the command did not run: {asked:?}");
}
