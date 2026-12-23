//! The CLI sign-in probe keeps no status output, and a signed-in Codex backend becomes a real
//! session provider for project agents (work order d505509d).

mod support;

use std::ffi::OsString;
use std::sync::Arc;
use std::time::Duration;

use dream_command_lib::app_supervisor::AppSupervisor;
use dream_command_lib::cli_signin::{probe, CliStatus};
use dream_command_lib::gate::Gate;
use dream_command_lib::supervisor::claude::ClaudeOptions;
use dream_command_lib::supervisor::codex::{CodexFactory, CodexOptions};
use dream_command_lib::supervisor::backend::{BackendFactory, StartSpec};
use dream_command_lib::supervisor::protocol::EventKind;
use support::{fake_claude, fake_codex, Dir};

fn received(project: &std::path::Path, key: &str) -> Vec<serde_json::Value> {
    std::fs::read_to_string(project.join("received.jsonl")).unwrap_or_default().lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .filter_map(|row| row.get(key).cloned())
        .collect()
}

#[test]
fn cli_status_child() {
    match std::env::var("DREAM_CMD_TEST_CLI_STATUS").as_deref() {
        Ok("signed-out") => std::process::exit(1),
        Ok("unavailable") => std::process::exit(7),
        Ok("hang") => std::thread::sleep(Duration::from_secs(2)),
        _ => {}
    }
}

fn fake_status(mode: &str, timeout: Duration) -> CliStatus {
    let env = vec![(OsString::from("DREAM_CMD_TEST_CLI_STATUS"), OsString::from(mode))];
    probe(&std::env::current_exe().unwrap(), &["--exact", "cli_status_child"], &env, timeout)
}

#[test]
fn cli_status_is_bounded_and_distinguishes_sign_in_from_missing_or_failed_clis() {
    assert_eq!(fake_status("signed-in", Duration::from_secs(3)), CliStatus::SignedIn);
    assert_eq!(fake_status("signed-out", Duration::from_secs(3)), CliStatus::SignedOut);
    assert_eq!(fake_status("unavailable", Duration::from_secs(3)), CliStatus::Unavailable);
    assert_eq!(fake_status("hang", Duration::from_millis(50)), CliStatus::TimedOut);
    assert_eq!(probe(std::path::Path::new("a-command-that-does-not-exist"), &[], &[], Duration::from_secs(1)), CliStatus::Missing);
}

#[test]
fn registered_codex_starts_project_agents_without_changing_claude_routing() {
    let dir = Dir::new();
    let project = dir.path().join("project");
    std::fs::create_dir(&project).unwrap();
    let claude = ClaudeOptions { program: fake_claude(), ..ClaudeOptions::default() };
    let codex = CodexOptions { program: fake_codex(), state_dir: Some(dir.path().join("codex-threads")), ..CodexOptions::default() };
    let app = AppSupervisor::open_with_codex(dir.path(), claude, Some(codex), Arc::new(Gate::new(dir.path()))).unwrap();
    assert_eq!(app.agent_backends(), ["antigravity", "claude", "codex", "grok"]);
    let project = project.to_string_lossy();
    let agent = app.create_agent(&project, "reviewer", "codex", None, "Review the work").unwrap();
    let started = app.start_agent(&agent.id).unwrap();
    assert!(matches!(&started.events[0].kind, EventKind::SessionStarted { backend, agent_id: Some(id), .. } if backend == "codex" && id == &agent.id));
    let plain = app.start(&project).unwrap();
    assert!(matches!(&plain.events[0].kind, EventKind::SessionStarted { backend, .. } if backend == "claude"));
    let dispatched = app.dispatch_command(&project, "Review this", Some("codex"), None).unwrap();
    assert_eq!(dispatched.backend, "codex");
    assert!(dispatched.events.iter().any(|event| matches!(&event.kind, EventKind::MessageSent { from, text } if from == "owner" && text == "Review this")));
    app.shutdown();
}

#[test]
fn registered_codex_is_not_offered_or_silently_replaced_when_it_is_unavailable() {
    let dir = Dir::new();
    let project = dir.path().join("project");
    std::fs::create_dir(&project).unwrap();
    let claude = ClaudeOptions { program: fake_claude(), ..ClaudeOptions::default() };
    let app = AppSupervisor::open(dir.path(), claude, Arc::new(Gate::new(dir.path()))).unwrap();
    assert_eq!(app.agent_backends(), ["antigravity", "claude", "grok"]);
    let project = project.to_string_lossy();
    let agent = app.create_agent(&project, "reviewer", "codex", None, "Review the work").unwrap();
    assert_eq!(app.start_agent(&agent.id).unwrap_err().code, "provider_unavailable");
    assert!(app.list().unwrap().is_empty());
}

#[test]
fn codex_agent_instructions_follow_the_saved_role_at_start_and_resume() {
    let dir = Dir::new();
    let project = dir.path().join("project");
    std::fs::create_dir(&project).unwrap();
    let open = || {
        let claude = ClaudeOptions { program: fake_claude(), ..ClaudeOptions::default() };
        let codex = CodexOptions { program: fake_codex(), state_dir: Some(dir.path().join("codex-threads")), ..CodexOptions::default() };
        AppSupervisor::open_with_codex(dir.path(), claude, Some(codex), Arc::new(Gate::new(dir.path()))).unwrap()
    };
    let app = open();
    let project_name = project.to_string_lossy();
    let agent = app.create_agent(&project_name, "reviewer", "codex", None, "Review before editing").unwrap();
    let started = app.start_agent(&agent.id).unwrap();
    assert_eq!(received(&project, "thread/start")[0]["developerInstructions"], "Review before editing");
    app.dispatch_command(&project_name, "Hello", Some("codex"), None).unwrap();
    assert_eq!(received(&project, "thread/start")[1]["developerInstructions"], serde_json::Value::Null, "a plain Codex session has no agent role");
    app.update_agent(&agent.id, "reviewer", "codex", None, "Check tests first").unwrap();
    app.shutdown();
    drop(app);

    let resumed = open();
    resumed.resume(&started.session_id).unwrap();
    assert_eq!(received(&project, "thread/resume")[0]["developerInstructions"], "Check tests first");
    resumed.shutdown();

    let codex = CodexFactory::new(CodexOptions { program: fake_codex(), ..CodexOptions::default() });
    let spec = StartSpec { session_id: "unconfigured".into(), backend: "codex".into(), cwd: project_name.into_owned(), resume: false, had_messages: false, agent_id: Some(agent.id), model: None };
    let error = codex.start(&spec, Arc::new(|_| {})).err().unwrap();
    assert!(error.contains("no way to read the instructions"));
}
