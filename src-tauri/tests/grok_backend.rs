//! Integration tests for the Grok ACP backend against the stand-in `examples/fake_grok.rs` (ADR 0027).

mod support;

use std::path::Path;
use std::sync::Arc;

use dream_command_lib::supervisor::backend::{StartSpec, ToolAccess, ToolAccessProvider};
use dream_command_lib::supervisor::claude::InstructionsOf;
use dream_command_lib::supervisor::grok::protocol::{acp_mcp_servers, normalize_tool};
use dream_command_lib::supervisor::grok::{Approvals, GrokFactory, GrokOptions};
use dream_command_lib::supervisor::protocol::{EventKind, RejectCode};
use serde_json::{json, Value};
use support::{count, fake_grok, words, Rig, WAIT};

fn received(work: &Path) -> Vec<Value> {
    std::fs::read_to_string(work.join("received.jsonl")).unwrap_or_default().lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
}

fn factory(state_dir: Option<&Path>, approvals: Approvals) -> GrokFactory {
    GrokFactory::new(GrokOptions::with_defaults(|options| {
        options.program = fake_grok();
        options.approvals = approvals;
        options.state_dir = state_dir.map(Path::to_path_buf);
        options.handshake_timeout = std::time::Duration::from_secs(15);
    }))
}

#[test]
fn handshake_streams_text_and_scrubs_the_environment() {
    std::env::set_var("GROK_API_KEY", "must-not-leak");
    std::env::set_var("XAI_API_KEY", "must-not-leak");
    std::env::set_var("CLAUDECODE", "1");

    let rig = Rig::with_factory(Arc::new(factory(None, Approvals::AskHost)), None);
    rig.start_as("s1", "grok");
    assert_eq!(rig.said("s1", "say first turn"), "first turn ");
    assert_eq!(rig.said("s1", "say second turn"), "second turn ");

    let events = received(&rig.work);
    let start = events.iter().find(|e| e["event"] == "start").expect("start logged");
    let args: Vec<&str> = start["args"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
    assert!(args.windows(2).any(|w| w == ["--permission-mode", "default"]), "{args:?}");
    let mode = args.iter().position(|a| *a == "--permission-mode").unwrap();
    let agent = args.iter().position(|a| *a == "agent").unwrap();
    assert!(mode < agent, "{args:?}");
    assert!(args.windows(4).any(|w| w == ["--no-subagents", "agent", "--no-leader", "stdio"]), "{args:?}");
    assert!(!args.iter().any(|a| a.contains("always-approve") || a.contains("yolo") || a.contains("sandbox")), "{args:?}");

    let env_names: Vec<&str> = start["env_names"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
    for forbidden in ["GROK_API_KEY", "XAI_API_KEY", "CLAUDECODE"] {
        assert!(!env_names.iter().any(|k| k.eq_ignore_ascii_case(forbidden)), "{forbidden} leaked into env: {env_names:?}");
    }
}

#[test]
fn agent_model_and_instructions_are_passed_and_missing_instructions_refuse_the_start() {
    let without = Rig::with_factory(Arc::new(factory(None, Approvals::AskHost)), None);
    let (code, msg) = without.refused(json!({"type": "start_session", "session_id": "s1", "backend": "grok", "cwd": without.work_text(), "agent_id": "a-1"}));
    assert_eq!(code, RejectCode::BackendUnavailable);
    assert!(msg.contains("instructions"), "{msg}");

    let f = factory(None, Approvals::AskHost).with_instructions(Arc::new(|id: &str| {
        assert_eq!(id, "a-1");
        Ok(Some("be terse and precise".to_string()))
    }) as InstructionsOf);
    let rig = Rig::with_factory(Arc::new(f), None);
    rig.ok(json!({"type": "start_session", "session_id": "s1", "backend": "grok", "cwd": rig.work_text(), "agent_id": "a-1", "model": "grok-4.5"}));
    assert_eq!(rig.said("s1", "model"), "grok-4.5");

    let events = received(&rig.work);
    let new_ev = events.iter().find(|e| e["event"] == "session/new").unwrap();
    assert_eq!(new_ev["params"]["_meta"]["rules"], "be terse and precise");
    let set = events.iter().find(|e| e["event"] == "session/set_config_option").unwrap();
    assert_eq!(set["params"]["configId"], "model");
    assert_eq!(set["params"]["value"], "grok-4.5");
}

#[test]
fn a_write_is_asked_one_at_a_time_and_refuse_mode_denies_without_the_owner() {
    let rig = Rig::with_factory(Arc::new(factory(None, Approvals::AskHost)), None);
    rig.start_as("s1", "grok");
    rig.ok(json!({"type": "send_message", "session_id": "s1", "from": "owner", "text": "two-asks"}));
    let log = rig.wait_log("s1", "first approval", WAIT, |l| count(l, "approval_requested") == 1);
    let first_id = log.iter().find_map(|e| match &e.kind {
        EventKind::ApprovalRequested { request_id, tool, .. } if tool == "Write" => Some(request_id.clone()),
        _ => None,
    }).expect("Write requested first");
    assert!(first_id.starts_with("grok-"), "{first_id}");
    rig.ok(json!({"type": "answer_approval", "session_id": "s1", "request_id": first_id, "allow": true}));
    let log = rig.wait_log("s1", "second approval", WAIT, |l| count(l, "approval_requested") == 2);
    let second_id = log.iter().find_map(|e| match &e.kind {
        EventKind::ApprovalRequested { request_id, tool, .. } if tool == "Bash" => Some(request_id.clone()),
        _ => None,
    }).expect("Bash requested second");
    rig.ok(json!({"type": "answer_approval", "session_id": "s1", "request_id": second_id, "allow": false}));
    let log = rig.wait_log("s1", "the turn to end", WAIT, |l| count(l, "turn_ended") == 1);
    assert!(words(&log).contains("first=allow second=deny"), "{}", words(&log));

    let refused = Rig::with_factory(Arc::new(factory(None, Approvals::Refuse)), None);
    refused.start_as("s2", "grok");
    refused.ok(json!({"type": "send_message", "session_id": "s2", "from": "owner", "text": "ask Write"}));
    let log = refused.wait_log("s2", "a refused write", WAIT, |l| count(l, "turn_ended") == 1);
    assert_eq!(count(&log, "approval_requested"), 0, "Refuse answers the CLI itself");
    assert!(words(&log).contains("Write deny"), "{}", words(&log));
}

#[test]
fn a_resume_loads_the_recorded_session_and_does_not_replay_its_history_into_the_log() {
    let state = support::Dir::new();
    let rig = Rig::with_factory(Arc::new(factory(Some(state.path()), Approvals::AskHost)), None);
    rig.start_as("s1", "grok");
    assert_eq!(rig.said("s1", "say hello"), "hello ");
    rig.ok(json!({"type": "suspend", "session_id": "s1"}));
    rig.ok(json!({"type": "resume", "session_id": "s1"}));
    assert_eq!(rig.said("s1", "say after resume"), "after resume ");
    assert!(!words(&rig.log("s1")).contains("REPLAYED_HISTORY_SHOULD_NOT_APPEAR"));
    let events = received(&rig.work);
    assert!(events.iter().any(|e| e["event"] == "session/load"), "resume must call session/load");
}

#[test]
fn tool_names_and_mcp_servers_match_what_grok_1_0_116_sent() {
    let write = json!({
        "toolCallId": "call-1",
        "kind": "edit",
        "rawInput": {"file_path": "C:/work/spike-out.txt", "content": "ok"},
        "_meta": {"x.ai/tool": {"name": "write", "kind": "write"}}
    });
    assert_eq!(normalize_tool(&write), "Write");
    let bash = json!({"kind": "execute", "_meta": {"x.ai/tool": {"name": "bash"}}});
    assert_eq!(normalize_tool(&bash), "Bash");
    assert_eq!(normalize_tool(&json!({"_meta": {"x.ai/tool": {"name": "run_terminal_command"}}})), "Bash");
    assert_eq!(normalize_tool(&json!({"_meta": {"x.ai/tool": {"name": "search"}}})), "WebSearch");
    assert_eq!(normalize_tool(&json!({"_meta": {"x.ai/tool": {"name": "read_file"}}})), "Read");
    let mcp = json!({"_meta": {"x.ai/tool": {"name": "call_mcp_tool"}}, "rawInput": {"server": "dream-command", "tool": "handoff_list"}});
    assert_eq!(normalize_tool(&mcp), "mcp__dream-command__handoff_list");
    assert_eq!(normalize_tool(&json!({"kind": "read"})), "Read");

    let access = ToolAccess {
        mcp_config: r#"{"mcpServers":{"dream-command":{"type":"http","url":"http://127.0.0.1:9","headers":{"Authorization":"Bearer ${DREAM_TOKEN}"}}}}"#.into(),
        env: vec![("DREAM_TOKEN".into(), "secret-token".into())],
        release: Box::new(|| {}),
        strict_mcp: false,
    };
    let servers = acp_mcp_servers(&access).unwrap();
    assert_eq!(servers[0]["headers"][0]["value"], "Bearer secret-token");
    assert!(!servers[0].to_string().contains("${DREAM_TOKEN}"));
}

/// A provider the host does not call. Present so the strict-MCP refusal can be reached.
struct Tools;

impl ToolAccessProvider for Tools {
    fn access_for(&self, _spec: &StartSpec) -> Option<ToolAccess> {
        Some(ToolAccess {
            mcp_config: r#"{"mcpServers":{"dream-command":{"type":"http","url":"http://127.0.0.1:9"}}}"#.into(),
            env: vec![],
            release: Box::new(|| {}),
            strict_mcp: true,
        })
    }
}

#[test]
fn strict_mcp_is_refused_before_a_process_starts() {
    let factory = factory(None, Approvals::AskHost).with_tool_access(Arc::new(Tools)).with_instructions(Arc::new(|_: &str| Ok(Some("x".into()))) as InstructionsOf);
    let rig = Rig::with_factory(Arc::new(factory), None);
    let (code, msg) = rig.refused(json!({"type": "start_session", "session_id": "s1", "backend": "grok", "cwd": rig.work_text(), "agent_id": "a-1"}));
    assert_eq!(code, RejectCode::BackendUnavailable);
    assert!(msg.contains("strict MCP"), "{msg}");
    assert!(!rig.work.join("received.jsonl").exists(), "process must not have spawned");
}
