//! Integration tests for the Antigravity ACP backend against the stand-in `examples/fake_agy.rs` (ADR 0028).

mod support;

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use dream_command_lib::gate::policy::ProfileName;
use dream_command_lib::gate::store::{rules_path, save, Rules};
use dream_command_lib::gate::Gate;
use dream_command_lib::supervisor::antigravity::protocol::{acp_mcp_servers, normalize_tool};
use dream_command_lib::supervisor::antigravity::{AntigravityFactory, AntigravityOptions, Approvals, Sandbox};
use dream_command_lib::supervisor::backend::{StartSpec, ToolAccess, ToolAccessProvider};
use dream_command_lib::supervisor::claude::InstructionsOf;
use dream_command_lib::supervisor::protocol::{EventKind, Outcome, RejectCode, SessionState};
use serde_json::{json, Value};
use support::{count, fake_agy, words, Dir, Rig, WAIT};

fn received(work: &Path) -> Vec<Value> {
    std::fs::read_to_string(work.join("received.jsonl"))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| serde_json::from_str(l).ok())
        .collect()
}

fn factory(state_dir: Option<&Path>, approvals: Approvals, sandbox: Sandbox) -> AntigravityFactory {
    AntigravityFactory::new(AntigravityOptions {
        program: fake_agy(),
        model: None,
        approvals,
        sandbox,
        state_dir: state_dir.map(Path::to_path_buf),
        handshake_timeout: std::time::Duration::from_secs(15),
    })
}

#[test]
fn handshake_streams_text_and_runs_multiple_turns_with_sandbox_and_scrubbed_env() {
    std::env::set_var("ANTIGRAVITY_SPIKE_LEAK", "must-not-leak");
    std::env::set_var("GEMINI_API_KEY", "must-not-leak");
    std::env::set_var("CLAUDECODE", "1");

    let rig = Rig::with_factory(Arc::new(factory(None, Approvals::AskHost, Sandbox::Enabled)), None);
    rig.start_as("s1", "antigravity");
    assert_eq!(rig.said("s1", "say first turn"), "first turn ");
    assert_eq!(rig.said("s1", "say second turn"), "second turn ");

    let events = received(&rig.work);
    let start = events.iter().find(|e| e["event"] == "start").expect("start logged");
    let args: Vec<&str> = start["args"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
    assert!(args.contains(&"acp") && args.contains(&"--process-per-session") && args.contains(&"--sandbox"), "{args:?}");
    assert!(!args.iter().any(|a| a.contains("dangerously")), "{args:?}");

    let env_names: Vec<&str> = start["env_names"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
    for forbidden in ["ANTIGRAVITY_SPIKE_LEAK", "GEMINI_API_KEY", "CLAUDECODE"] {
        assert!(!env_names.iter().any(|k| k.eq_ignore_ascii_case(forbidden)), "{forbidden} leaked into env: {env_names:?}");
    }
}

#[test]
fn sandbox_disabled_with_refuse_approvals_is_refused_before_spawning() {
    let rig = Rig::with_factory(Arc::new(factory(None, Approvals::Refuse, Sandbox::Disabled)), None);
    let (code, msg) = rig.refused(json!({"type": "start_session", "session_id": "s1", "backend": "antigravity", "cwd": rig.work_text()}));
    assert_eq!(code, RejectCode::BackendUnavailable);
    assert!(msg.contains("sandbox"), "{msg}");
    assert!(!rig.work.join("received.jsonl").exists(), "process must not have spawned");
}

#[test]
fn agent_model_and_instructions_are_passed_and_missing_instructions_provider_refuses() {
    let without = Rig::with_factory(Arc::new(factory(None, Approvals::AskHost, Sandbox::Enabled)), None);
    let (code, msg) = without.refused(json!({
        "type": "start_session",
        "session_id": "s1",
        "backend": "antigravity",
        "cwd": without.work_text(),
        "agent_id": "a-1",
    }));
    assert_eq!(code, RejectCode::BackendUnavailable);
    assert!(msg.contains("instructions"), "{msg}");

    let f = factory(None, Approvals::AskHost, Sandbox::Enabled).with_instructions(Arc::new(|id: &str| {
        assert_eq!(id, "a-1");
        Ok(Some("be terse and precise".to_string()))
    }) as InstructionsOf);
    let rig = Rig::with_factory(Arc::new(f), None);
    rig.ok(json!({
        "type": "start_session",
        "session_id": "s1",
        "backend": "antigravity",
        "cwd": rig.work_text(),
        "agent_id": "a-1",
        "model": "gemini-4-hydrogen-low",
    }));
    assert_eq!(rig.said("s1", "model"), "gemini-4-hydrogen-low");

    let events = received(&rig.work);
    let new_ev = events.iter().find(|e| e["event"] == "session/new").unwrap();
    assert_eq!(new_ev["params"]["_meta"]["antigravity"]["systemPrompt"]["append"], "be terse and precise");
}

#[test]
fn approvals_queue_one_at_a_time_and_refuse_mode_denies_without_prompting_host() {
    let rig = Rig::with_factory(Arc::new(factory(None, Approvals::AskHost, Sandbox::Enabled)), None);
    rig.start_as("s1", "antigravity");
    rig.ok(json!({"type": "send_message", "session_id": "s1", "from": "owner", "text": "two-asks"}));
    let log = rig.wait_log("s1", "first approval", WAIT, |l| count(l, "approval_requested") == 1);
    let first_id = log
        .iter()
        .find_map(|e| match &e.kind {
            EventKind::ApprovalRequested { request_id, tool, .. } if tool == "Write" => Some(request_id.clone()),
            _ => None,
        })
        .expect("Write requested first");
    rig.ok(json!({"type": "answer_approval", "session_id": "s1", "request_id": first_id, "allow": true}));

    let log = rig.wait_log("s1", "second approval", WAIT, |l| count(l, "approval_requested") == 2);
    let second_id = log
        .iter()
        .rev()
        .find_map(|e| match &e.kind {
            EventKind::ApprovalRequested { request_id, tool, .. } if tool == "Bash" => Some(request_id.clone()),
            _ => None,
        })
        .expect("Bash requested second");
    rig.ok(json!({"type": "answer_approval", "session_id": "s1", "request_id": second_id, "allow": false}));

    let log = rig.wait_log("s1", "turn end", WAIT, |l| count(l, "turn_ended") == 1);
    assert_eq!(words(&log), "first=allow second=deny ");

    let r2 = Rig::with_factory(Arc::new(factory(None, Approvals::Refuse, Sandbox::Enabled)), None);
    r2.start_as("s2", "antigravity");
    let evs = r2.turn("s2", "ask Bash");
    assert_eq!(words(&evs), "Bash deny ");
    assert_eq!(count(&evs, "approval_requested"), 0);
}

#[test]
fn call_mcp_tool_normalizes_for_handoffs_and_connections_gate_capabilities() {
    assert_eq!(
        normalize_tool(&json!({"name": "call_mcp_tool", "args": {"ServerName": "dream-command", "ToolName": "send_task"}})),
        "mcp__dream-command__send_task"
    );
    assert_eq!(normalize_tool(&json!({"name": "read_file"})), "Read");
    assert_eq!(normalize_tool(&json!({"name": "write_file"})), "Write");
    assert_eq!(normalize_tool(&json!({"name": "edit_file"})), "Edit");
    assert_eq!(normalize_tool(&json!({"name": "run_command"})), "Bash");
    assert_eq!(normalize_tool(&json!({"name": "search_web", "kind": "search"})), "WebFetch");
    assert_eq!(normalize_tool(&json!({"name": "custom_vendor_tool", "kind": "execute"})), "custom_vendor_tool");
    assert_eq!(normalize_tool(&json!({"name": "", "kind": "execute"})), "Bash");

    let app = Dir::new();
    save(&rules_path(app.path()), &Rules { profile: ProfileName::Reviewer, ..Rules::default() }).unwrap();
    let gate = Arc::new(Gate::new(app.path()));
    let rig = Rig::with_factory(Arc::new(factory(None, Approvals::AskHost, Sandbox::Enabled)), Some(gate));
    rig.start_as("s1", "antigravity");

    let h = rig.turn("s1", "mcp dream-command send_task");
    assert_eq!(words(&h), "mcp dream-command/send_task allow ");

    let c = rig.turn("s1", "mcp dream-command github__list_issues");
    assert_eq!(words(&c), "mcp dream-command/github__list_issues deny ");
}

#[test]
fn interrupt_cancels_pending_permission_and_session_accepts_next_turn() {
    let rig = Rig::with_factory(Arc::new(factory(None, Approvals::AskHost, Sandbox::Enabled)), None);
    rig.start_as("s1", "antigravity");
    rig.ok(json!({"type": "send_message", "session_id": "s1", "from": "owner", "text": "wait-cancel"}));
    rig.wait_log("s1", "approval waiting", WAIT, |l| count(l, "approval_requested") == 1);
    rig.ok(json!({"type": "interrupt", "session_id": "s1"}));
    let log = rig.wait_log("s1", "cancelled turn", WAIT, |l| count(l, "turn_ended") == 1);
    assert!(matches!(log.last().unwrap().kind, EventKind::TurnEnded { ok: false, .. }));
    assert_eq!(rig.state("s1"), Some(SessionState::Idle));
    assert_eq!(rig.said("s1", "say recovered"), "recovered ");
}

#[test]
fn resume_loads_existing_session_without_duplicating_replay_and_refuses_missing_session() {
    let state = Dir::new();
    let rig = Rig::with_factory(Arc::new(factory(Some(state.path()), Approvals::AskHost, Sandbox::Enabled)), None);
    rig.start_as("s1", "antigravity");
    assert_eq!(rig.said("s1", "say before suspend"), "before suspend ");
    rig.ok(json!({"type": "suspend", "session_id": "s1"}));
    rig.ok(json!({"type": "resume", "session_id": "s1"}));
    let reply = rig.said("s1", "say after resume");
    assert_eq!(reply, "after resume ");
    assert!(!words(&rig.log("s1")).contains("REPLAYED_HISTORY_SHOULD_NOT_APPEAR"));

    rig.ok(json!({"type": "suspend", "session_id": "s1"}));
    std::fs::write(state.path().join("acp-sessions.json"), r#"{"s1": "does-not-exist"}"#).unwrap();
    let (code, msg) = rig.refused(json!({"type": "resume", "session_id": "s1"}));
    assert_eq!(code, RejectCode::BackendUnavailable);
    assert!(msg.contains("could not continue"), "{msg}");
}

struct StubTools {
    released: Arc<AtomicBool>,
}

impl ToolAccessProvider for StubTools {
    fn access_for(&self, _spec: &StartSpec) -> Option<ToolAccess> {
        let released = self.released.clone();
        Some(ToolAccess {
            mcp_config: json!({
                "mcpServers": {
                    "dream-command": {
                        "type": "http",
                        "url": "http://127.0.0.1:49999/mcp",
                        "headers": {"Authorization": "Bearer ${DREAM_COMMAND_HANDOFF_TOKEN}"}
                    }
                }
            })
            .to_string(),
            env: vec![("DREAM_COMMAND_HANDOFF_TOKEN".to_string(), "tok-secret-xyz".to_string())],
            release: Box::new(move || released.store(true, Ordering::SeqCst)),
            strict_mcp: false,
        })
    }
}

#[test]
fn tool_access_translates_to_acp_mcp_servers_never_on_argv_and_revokes_on_stop() {
    let released = Arc::new(AtomicBool::new(false));
    let access = StubTools { released: released.clone() }
        .access_for(&StartSpec {
            session_id: "x".into(),
            backend: "antigravity".into(),
            cwd: ".".into(),
            resume: false,
            had_messages: false,
            agent_id: Some("a1".into()),
            model: None,
        })
        .unwrap();
    let translated = acp_mcp_servers(&access).unwrap();
    assert_eq!(translated[0]["name"], "dream-command");
    assert_eq!(translated[0]["type"], "http");
    assert_eq!(translated[0]["headers"][0], json!({"name": "Authorization", "value": "Bearer tok-secret-xyz"}));

    let released2 = Arc::new(AtomicBool::new(false));
    let f = factory(None, Approvals::AskHost, Sandbox::Enabled)
        .with_instructions(Arc::new(|_| Ok(None)))
        .with_tool_access(Arc::new(StubTools { released: released2.clone() }));
    let rig = Rig::with_factory(Arc::new(f), None);
    rig.ok(json!({
        "type": "start_session",
        "session_id": "s1",
        "backend": "antigravity",
        "cwd": rig.work_text(),
        "agent_id": "a1",
    }));

    let events = received(&rig.work);
    let start = events.iter().find(|e| e["event"] == "start").unwrap();
    assert!(!start.to_string().contains("tok-secret-xyz"), "token must never appear on argv");
    let new_ev = events.iter().find(|e| e["event"] == "session/new").unwrap();
    assert_eq!(new_ev["params"]["mcpServers"][0]["headers"][0]["value"], "Bearer tok-secret-xyz");

    assert!(!released2.load(Ordering::SeqCst));
    rig.ok(json!({"type": "end", "session_id": "s1"}));
    assert!(released2.load(Ordering::SeqCst), "token release must fire on stop");
}

#[test]
fn unexpected_process_exit_masks_secrets_in_stderr() {
    let rig = Rig::with_factory(Arc::new(factory(None, Approvals::AskHost, Sandbox::Enabled)), None);
    rig.start_as("s1", "antigravity");
    let Outcome::Ok { .. } = rig.send_raw("s1", "die") else { panic!("send failed") };
    let log = rig.wait_log("s1", "backend failed", WAIT, |l| count(l, "backend_failed") == 1);
    let reason = log
        .iter()
        .find_map(|e| match &e.kind {
            EventKind::BackendFailed { reason } => Some(reason.as_str()),
            _ => None,
        })
        .unwrap();
    assert!(reason.contains("exit code 42"), "{reason}");
    assert!(!reason.contains("sk-super-secret-value-1234567890"), "secret must be masked: {reason}");
}

struct StrictTools {
    released: Arc<AtomicBool>,
}

impl ToolAccessProvider for StrictTools {
    fn access_for(&self, _spec: &StartSpec) -> Option<ToolAccess> {
        let released = self.released.clone();
        Some(ToolAccess {
            mcp_config: json!({"mcpServers": {}}).to_string(),
            env: vec![],
            release: Box::new(move || released.store(true, Ordering::SeqCst)),
            strict_mcp: true,
        })
    }
}

#[test]
fn strict_mcp_refuses_start_and_revokes_token() {
    let released = Arc::new(AtomicBool::new(false));
    let f = factory(None, Approvals::AskHost, Sandbox::Enabled)
        .with_instructions(Arc::new(|_| Ok(None)))
        .with_tool_access(Arc::new(StrictTools { released: released.clone() }));
    let rig = Rig::with_factory(Arc::new(f), None);
    let (code, msg) = rig.refused(json!({
        "type": "start_session",
        "session_id": "s1",
        "backend": "antigravity",
        "cwd": rig.work_text(),
        "agent_id": "a1",
    }));
    assert_eq!(code, RejectCode::BackendUnavailable);
    assert!(msg.contains("strict MCP mode is not yet supported"), "{msg}");
    assert!(released.load(Ordering::SeqCst), "token release must fire when strict mode refuses start");
    assert!(!rig.work.join("received.jsonl").exists(), "process must not have spawned");
}
