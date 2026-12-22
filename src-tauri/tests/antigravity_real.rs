//! Real-CLI integration tests against the installed `agy acp` binary (ADR 0028).
//!
//! Run manually with:
//! `cargo test --manifest-path src-tauri/Cargo.toml --test antigravity_real -- --ignored --test-threads=1`

mod support;

use std::sync::Arc;
use std::time::Duration;

use dream_command_lib::app_supervisor::AppSupervisor;
use dream_command_lib::commands::audit_log::{log_path, read_log};
use dream_command_lib::gate::policy::{Decision, ProfileName, Rule, Scope, Target};
use dream_command_lib::gate::store::{rules_path, save, Rules};
use dream_command_lib::gate::Gate;
use dream_command_lib::supervisor::antigravity::{AntigravityFactory, AntigravityOptions, Approvals, Sandbox};
use dream_command_lib::supervisor::claude::ClaudeOptions;
use dream_command_lib::supervisor::protocol::EventKind;
use serde_json::json;
use support::{count, fake_claude, wait_until, words, Dir, Rig};

const REAL_WAIT: Duration = Duration::from_secs(90);

fn real_factory(state_dir: Option<&std::path::Path>) -> Arc<AntigravityFactory> {
    Arc::new(AntigravityFactory::new(AntigravityOptions {
        model: Some("gemini-4-hydrogen-low".to_string()),
        approvals: Approvals::AskHost,
        sandbox: Sandbox::Enabled,
        state_dir: state_dir.map(std::path::Path::to_path_buf),
        handshake_timeout: Duration::from_secs(60),
        ..AntigravityOptions::default()
    }))
}

#[test]
#[ignore = "starts the real agy acp server"]
fn a_real_turn_streams_and_the_same_process_takes_a_second_turn() {
    let rig = Rig::with_factory(real_factory(None), None);
    rig.start_as("r1", "antigravity");
    let first = rig.turn_within("r1", "Reply with exactly: hello-real", REAL_WAIT);
    assert!(words(&first).to_lowercase().contains("hello-real"), "{:?}", words(&first));
    let second = rig.turn_within("r1", "Reply with exactly: second-real", REAL_WAIT);
    assert!(words(&second).to_lowercase().contains("second-real"), "{:?}", words(&second));
}

#[test]
#[ignore = "starts the real agy acp server"]
fn a_real_command_is_denied_by_the_gate_and_logged_in_a_verified_audit_chain() {
    let app = Dir::new();
    save(
        &rules_path(app.path()),
        &Rules {
            profile: ProfileName::Builder,
            rules: vec![Rule {
                id: "deny-bash".into(),
                target: Target::Tool("Bash".into()),
                decision: Decision::Deny,
                scope: Scope::User,
                set_at: "2026-12-22T12:00:00Z".into(),
                set_by: "owner".into(),
            }],
            ..Rules::default()
        },
    )
    .unwrap();
    let gate = Arc::new(Gate::new(app.path()));
    let rig = Rig::with_factory(real_factory(None), Some(gate));
    rig.start_as("r2", "antigravity");
    let marker = rig.work.join("should-not-exist.txt");
    let evs = rig.turn_within(
        "r2",
        "Run a shell command: Set-Content -Path should-not-exist.txt -Value bad",
        REAL_WAIT,
    );
    assert!(!marker.exists(), "denied command must not have run");
    assert!(count(&evs, "approval_decided") >= 1, "gate should have decided: {evs:?}");
    let view = read_log(&log_path(app.path()), None).unwrap();
    assert!(view.verification.ok, "audit chain must verify: {:?}", view.verification);
    assert!(view.records.iter().any(|r| r.record.decision.as_deref() == Some("deny")));
}

#[test]
#[ignore = "starts the real agy acp server"]
fn a_real_session_resumes_across_processes_and_recalls_a_codeword() {
    let state = Dir::new();
    let rig = Rig::with_factory(real_factory(Some(state.path())), None);
    rig.start_as("r3", "antigravity");
    let _ = rig.turn_within("r3", "Remember the codeword: cobalt-88. Reply with only: noted", REAL_WAIT);
    rig.ok(json!({"type": "suspend", "session_id": "r3"}));
    rig.ok(json!({"type": "resume", "session_id": "r3"}));
    let recalled = rig.turn_within("r3", "What codeword did I ask you to remember? Reply with just the codeword.", REAL_WAIT);
    assert!(words(&recalled).to_lowercase().contains("cobalt-88"), "{:?}", words(&recalled));
    assert!(recalled.iter().any(|e| matches!(e.kind, EventKind::TurnEnded { ok: true, .. })));
}

#[test]
#[ignore = "starts the real agy acp server"]
fn a_real_antigravity_agent_calls_the_handoff_server_through_the_approval_gate() {
    let dir = Dir::new();
    let work = dir.path().join("work");
    std::fs::create_dir(&work).unwrap();
    let claude_opts = ClaudeOptions { program: fake_claude(), ..ClaudeOptions::default() };
    let agy_opts = AntigravityOptions {
        model: Some("gemini-4-hydrogen-low".to_string()),
        approvals: Approvals::AskHost,
        sandbox: Sandbox::Enabled,
        state_dir: Some(dir.path().join("sessions").join("antigravity")),
        handshake_timeout: Duration::from_secs(60),
        ..AntigravityOptions::default()
    };
    let gate = Arc::new(Gate::new(dir.path()));
    let sup = AppSupervisor::open_with_backends(dir.path(), claude_opts, None, Some(agy_opts), gate).unwrap();
    let project = work.to_string_lossy().to_string();
    let agent = sup.create_agent(&project, "gemini-lead", "antigravity", Some("gemini-4-hydrogen-low"), "").unwrap();
    let sid = sup.start_agent(&agent.id).unwrap().session_id;
    sup.send(&sid, "Call the check_replies tool from the dream-command MCP server and tell me what it returned.").unwrap();
    let mut log = Vec::new();
    wait_until("turn to end", REAL_WAIT, || {
        log = sup.replay(&sid, 0).unwrap();
        count(&log, "turn_ended") >= 1
    });
    let decided = log.iter().find_map(|e| match &e.kind {
        EventKind::ApprovalDecided { allow, by, audit_unavailable, .. } => Some((*allow, by.clone(), *audit_unavailable)),
        _ => None,
    });
    assert!(
        matches!(decided, Some((true, _, false))),
        "expected Reviewer profile to allow handoff tool automatically, got {decided:?}; text={:?}",
        words(&log)
    );
    let view = read_log(&log_path(dir.path()), None).unwrap();
    assert!(view.verification.ok, "audit chain must verify: {:?}", view.verification);
    assert!(
        view.records.iter().any(|r| {
            r.record.decision.as_deref() == Some("allow")
                && r.record.detail.as_deref().unwrap_or("").contains("mcp__dream-command__check_replies")
        }),
        "expected allow record for mcp__dream-command__check_replies: {:?}",
        view.records
    );
    sup.shutdown();
}
