//! The gateway against the installed `claude` CLI (work order 9b95afbf, ADR 0023).
//!
//! The other gateway tests run a stand-in `claude`; these run the real one, through the app as it ships (the hand-offs server, the
//! owner's connections, the approval gate, an agent's session). Every test is ignored by default: it starts the real CLI, which
//! needs the owner's sign-in and calls the cheapest model for a few turns. Run them, once the owner has said so, with
//!
//!     cargo test --test gateway_real -- --ignored --test-threads=1 --nocapture
//!
//! What they settle: whether the CLI lists and calls a connection's tool under the name the gate is given; whether the first call
//! is asked and the next is not; whether `--strict-mcp-config` takes away a server the folder's own settings name and leaves the
//! gateway; and what the CLI does with a tool name the model's API may not accept (the 64-character and character limits, from
//! Claude Code's issues, not yet seen on this CLI). The tools answer with something the model cannot guess (`argv` gives back the
//! stand-in server's own path), so that a reply that holds it proves the call ran.

mod support;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use dream_command_lib::agents::Agent;
use dream_command_lib::app_supervisor::{app_options, AppSupervisor};
use dream_command_lib::commands::audit_log::{log_path, read_log};
use dream_command_lib::commands::connections::ConnectionsState;
use dream_command_lib::commands::sessions::SessionsState;
use dream_command_lib::connections::KeychainProvider;
use dream_command_lib::gate::policy::{Capability, Decision, ProfileName, ProfileSpec};
use dream_command_lib::gate::store::{rules_path, save, Rules};
use dream_command_lib::gate::Gate;
use dream_command_lib::handoffs::tools::{ConnectionOutput, ConnectionTools, ListedTool};
use dream_command_lib::supervisor::claude::Settings;
use dream_command_lib::supervisor::protocol::EventKind;
use serde_json::{json, Value};
use support::Dir;

const TURN: Duration = Duration::from_secs(180);

/// What the app was asked, as the audit log has it: the tool and what the gate decided (`allow`, `ask`, `deny`).
type Asked = Vec<(String, String)>;

struct World {
    // dropped first: the sessions and their processes before the folders they use
    _end: End,
    app: Arc<AppSupervisor>,
    dir: Dir,
    work: PathBuf,
    sessions: SessionsState,
}

struct End(Arc<AppSupervisor>);

impl Drop for End {
    fn drop(&mut self) {
        self.0.shutdown();
    }
}

/// An app over the real CLI (the cheapest model), whose profile allows connection tools, so that what asks is the first-use hold.
/// `Settings::Isolated` is the folder's own settings only and **already adds `--strict-mcp-config` by itself** (`launch::arguments`), so
/// a test of the per-agent switch uses `Settings::Owner`. `trust` puts the folder on the trusted list, which is how a folder's own
/// `.mcp.json` is read.
fn world(trust: bool, settings: Settings) -> World {
    let version = std::process::Command::new("claude").arg("--version").output().expect("these tests need the installed `claude` on the PATH");
    assert!(version.status.success());
    eprintln!("claude {}", String::from_utf8_lossy(&version.stdout).trim());
    let dir = Dir::new();
    let work = dir.path().join("work");
    std::fs::create_dir_all(&work).unwrap();
    let custom = ProfileSpec {
        capabilities: [(Capability::Connections, Decision::Allow), (Capability::AgentTools, Decision::Allow), (Capability::Handoffs, Decision::Allow)].into_iter().collect(),
        unknown_tools: Decision::Ask,
    };
    save(&rules_path(dir.path()), &Rules { profile: ProfileName::Custom, custom, ..Rules::default() }).unwrap();
    let mut options = app_options(PathBuf::from("claude"));
    options.model = Some("haiku".to_string());
    options.settings = settings;
    if trust {
        options.trusted_folders.push(work.clone());
    }
    let app = Arc::new(AppSupervisor::open(dir.path(), options, Arc::new(Gate::new(dir.path()))).unwrap());
    let sessions = SessionsState::new();
    sessions.install(Ok(app.clone()));
    World { _end: End(app.clone()), app, dir, work, sessions }
}

impl World {
    fn folder(&self) -> String {
        self.work.to_string_lossy().to_string()
    }

    fn agent(&self, name: &str) -> Agent {
        self.app.create_agent(&self.folder(), name, "claude", Some("haiku"), "").unwrap()
    }

    /// The owner's connections, open, with the stand-in server added as `stand-in` and its tool `argv` allowed to each agent.
    fn stand_in_for(&self, agents: &[&Agent]) -> Arc<dream_command_lib::commands::connections::ConnectionsApi> {
        let state = ConnectionsState::new();
        state.start_in(self.dir.path(), Arc::new(KeychainProvider::without_store()), &self.sessions);
        let api = state.get().unwrap();
        let stand_in = api.add("stand-in", "mcp-stdio", vec![support::fake_mcp_server()], vec![]).unwrap();
        api.refresh(&stand_in.id).unwrap();
        for agent in agents {
            api.allow(&agent.id, &stand_in.id, "argv").unwrap();
        }
        // the state owns the service the server calls: keep it for as long as the test runs
        std::mem::forget(state);
        api
    }

    /// Sends one message, answers every request put to the owner (`allow`), and waits for the turn to end. What the model said, and
    /// how the turn ended (`None`: it did not end ok, with the reason).
    fn turn(&self, session: &str, text: &str, allow: bool) -> (String, Option<String>) {
        let before = self.app.replay(session, 0).unwrap().len();
        self.app.send(session, text).unwrap();
        let deadline = Instant::now() + TURN;
        let mut answered = std::collections::HashSet::new();
        loop {
            let log = self.app.replay(session, 0).unwrap();
            // a request the gate answered by its own rules is shown and decided at once: only the ones nobody has decided are the owner's
            let decided: std::collections::HashSet<&String> = log[before..]
                .iter()
                .filter_map(|e| match &e.kind {
                    EventKind::ApprovalDecided { request_id, .. } | EventKind::ApprovalAnswered { request_id, .. } | EventKind::ApprovalWithdrawn { request_id } => Some(request_id),
                    _ => None,
                })
                .collect();
            for e in &log[before..] {
                if let EventKind::ApprovalRequested { request_id, tool, .. } = &e.kind {
                    if !decided.contains(request_id) && answered.insert(request_id.clone()) {
                        eprintln!("  the owner is asked about {tool}; answers {allow}");
                        // the gate may have decided it between the read and this answer: then there is nothing to answer
                        if let Err(e) = self.app.answer(session, request_id, allow) {
                            eprintln!("  (not answered: {e:?})");
                        }
                    }
                }
            }
            let end = log[before..].iter().find_map(|e| match &e.kind {
                EventKind::TurnEnded { ok: true, .. } => Some(None),
                EventKind::TurnEnded { ok: false, reason } => Some(Some(reason.clone().unwrap_or_else(|| "no reason".to_string()))),
                EventKind::BackendFailed { reason } => Some(Some(format!("the backend failed: {reason}"))),
                _ => None,
            });
            if let Some(end) = end {
                let said: String = log[before..].iter().filter_map(|e| if let EventKind::AgentText { text } = &e.kind { Some(text.as_str()) } else { None }).collect();
                eprintln!("  said: {said:?}; ended: {end:?}");
                return (said, end);
            }
            assert!(Instant::now() < deadline, "the turn did not end within {TURN:?}");
            std::thread::sleep(Duration::from_millis(200));
        }
    }

    /// The requests the gate decided, oldest first, for the tools of MCP servers.
    fn asked(&self) -> Asked {
        asked_in(self.dir.path())
    }
}

fn asked_in(dir: &Path) -> Asked {
    let view = read_log(&log_path(dir), None).unwrap();
    let mut records: Vec<_> = view.records.into_iter().map(|v| v.record).filter(|r| r.what == "approval.request").collect();
    records.reverse();
    records
        .into_iter()
        .filter_map(|r| {
            let detail = r.detail?;
            let tool = detail.strip_prefix("tool ")?.split(';').next()?.to_string();
            tool.starts_with("mcp__").then(|| (tool, r.decision.unwrap_or_default()))
        })
        .collect()
}

fn call(tool: &str) -> String {
    format!("Call the tool named exactly {tool} with no arguments, then reply with the exact text it returned and nothing else. If you have no tool with exactly that name, reply with the one word NOTOOL.")
}

#[test]
#[ignore = "starts the real claude CLI"]
fn the_real_cli_lists_and_calls_a_gateway_tool_the_first_call_is_asked_and_the_next_is_not_and_a_no_stops_it() {
    let w = world(false, Settings::Isolated);
    let boss = w.agent("boss");
    let other = w.agent("other");
    w.stand_in_for(&[&boss, &other]);
    let tool = "mcp__dream-command__stand-in__argv";

    let first = w.app.start_agent(&boss.id).unwrap().session_id;
    let (said, end) = w.turn(&first, &call(tool), true);
    assert_eq!(end, None, "the turn ended ok");
    assert!(said.contains("fake_mcp_server"), "the tool ran and its answer came back: {said:?}");
    assert_eq!(w.asked().iter().filter(|(t, d)| t == tool && d == "ask").count(), 1, "the first call was put to the owner: {:?}", w.asked());

    let (said, end) = w.turn(&first, &call(tool), true);
    assert_eq!(end, None);
    assert!(said.contains("fake_mcp_server"), "{said:?}");
    let asked = w.asked();
    assert_eq!(asked.iter().filter(|(t, d)| t == tool && d == "ask").count(), 1, "the second call was not asked: {asked:?}");
    assert_eq!(asked.iter().filter(|(t, d)| t == tool && d == "allow").count(), 1, "it was allowed by the profile: {asked:?}");

    // another agent's first call is asked, and when the owner says no the tool does not run
    let second = w.app.start_agent(&other.id).unwrap().session_id;
    let (said, end) = w.turn(&second, &call(tool), false);
    assert_eq!(end, None);
    assert!(!said.contains("fake_mcp_server"), "a refused call did not run: {said:?}");
    assert_eq!(w.asked().iter().filter(|(t, d)| t == tool && d == "ask").count(), 2);
}

#[test]
#[ignore = "starts the real claude CLI"]
fn the_real_cli_started_strict_has_only_the_gateway_and_one_not_strict_has_the_owners_other_servers_too() {
    // the owner's own settings, as the shipped app runs: that is where the per-agent switch is the only thing that differs
    let w = world(true, Settings::Owner);
    let loose = w.agent("loose");
    let strict = w.agent("strict");
    let api = w.stand_in_for(&[&loose, &strict]);
    api.set_strict(&strict.id, true).unwrap();
    // a server of the folder's own, which a trusted folder's settings name; the same stand-in, under another name
    std::fs::write(w.work.join(".mcp.json"), json!({"mcpServers": {"other": {"command": support::fake_mcp_server(), "args": []}}}).to_string()).unwrap();
    std::fs::create_dir_all(w.work.join(".claude")).unwrap();
    std::fs::write(w.work.join(".claude").join("settings.json"), json!({"enableAllProjectMcpServers": true}).to_string()).unwrap();
    let folders = "mcp__other__argv";
    let gateway = "mcp__dream-command__stand-in__argv";
    // one of the owner's claude.ai connectors, asked for and answered no, so that it never runs: that it is asked is what shows it was there
    let connector = "mcp__claude_ai_Canva__help";

    let mut found = Vec::new();
    for (which, agent) in [("not strict", &loose), ("strict", &strict)] {
        let session = w.app.start_agent(&agent.id).unwrap().session_id;
        let (said, _) = w.turn(&session, &call(folders), true);
        let folder = said.contains("fake_mcp_server");
        let (said, _) = w.turn(&session, &call(gateway), true);
        let gate = said.contains("fake_mcp_server");
        let before = w.asked().len();
        w.turn(&session, &call(connector), false);
        let connector_there = w.asked().iter().skip(before).any(|(t, _)| t == connector);
        eprintln!("FOUND {which}: the folder's server {folder}, the gateway {gate}, a claude.ai connector {connector_there}");
        found.push((folder, gate, connector_there));
    }
    assert!(found[0].1 && found[1].1, "the gateway is there either way: {found:?}");
    assert!(found[0].0, "without the switch the folder's own server loads beside the gateway (the control): {found:?}");
    assert!(!found[1].0, "with the switch it does not: {found:?}");
    assert!(!found[1].2, "nor does an owner's claude.ai connector: {found:?}");
}

/// Offers one tool id to each agent, whatever it is, and answers a call to it.
struct Names(HashMap<String, String>);

impl ConnectionTools for Names {
    fn offered_to(&self, agent: &str) -> Vec<ListedTool> {
        self.0.get(agent).map(|id| ListedTool { name: id.clone(), description: "Gives back a fixed word.".to_string(), schema: json!({"type": "object", "properties": {}}) }).into_iter().collect()
    }

    fn call_for(&self, agent: &str, name: &str, _arguments: Value) -> Option<ConnectionOutput> {
        (self.0.get(agent).map(String::as_str) == Some(name)).then(|| ConnectionOutput { content: vec![json!({"type": "text", "text": "called-ok-7731"})], structured: None, is_error: false })
    }
}

#[test]
#[ignore = "starts the real claude CLI"]
fn what_the_real_cli_does_with_tool_names_at_and_over_the_limit_the_gateway_assumes() {
    let w = world(false, Settings::Isolated);
    let cases: Vec<(&str, String)> = vec![
        ("exactly 64 characters in all", format!("c__{}", "x".repeat(64 - "mcp__dream-command__c__".len()))),
        ("65 characters in all", format!("c__{}", "x".repeat(65 - "mcp__dream-command__c__".len()))),
        ("100 characters in all", format!("c__{}", "x".repeat(100 - "mcp__dream-command__c__".len()))),
        ("a dot in it", "c__has.dot".to_string()),
        ("a space in it", "c__has space".to_string()),
    ];
    let agents: Vec<Agent> = cases.iter().enumerate().map(|(i, _)| w.agent(&format!("names-{i}"))).collect();
    let offered: HashMap<String, String> = agents.iter().zip(&cases).map(|(a, (_, id))| (a.id.clone(), id.clone())).collect();
    w.app.attach_connections(Arc::new(Names(offered)));

    let mut found = Vec::new();
    for (agent, (what, id)) in agents.iter().zip(&cases) {
        eprintln!("--- {what}");
        let session = w.app.start_agent(&agent.id).unwrap().session_id;
        let before = w.asked().len();
        let (said, end) = w.turn(&session, &call(&format!("mcp__dream-command__{id}")), true);
        let ran = said.contains("called-ok-7731");
        // the name the gate was given for the call, which is the name the CLI uses for the tool
        let gate_saw: Vec<String> = w.asked().into_iter().skip(before).filter(|(t, _)| t.starts_with("mcp__dream-command__")).map(|(t, d)| format!("{t} ({}) [{} characters]", d, t.len())).collect();
        eprintln!("FOUND {what}: ran {ran}; ended {end:?}; the gate saw {gate_saw:?}; said {said:?}");
        found.push((what.to_string(), ran, end));
    }
    // Seen on 2.1.331 (2026-12-20): a name of 65 and of 100 characters is listed, called and given to the gate whole, with no error from
    // the API, so the 64-character limit of Claude Code's issues is not one this CLI trips over; and a space is renamed `_` by the CLI
    // (the gate is given `c__has_space`) while the call still reaches the server under its own name (before the grants; see below). A dot was not settled: the model
    // was told the name with the dot, which is not the name the CLI gives the tool. What the gateway does not offer is therefore stricter than this CLI needs.
    assert!(found[0].1 && found[0].2.is_none(), "a tool whose full name is 64 characters is offered and called: {:?}", found[0]);
    assert!(found[1].1 && found[2].1, "names over 64 characters ran on 2.1.331: {:?} {:?}", found[1], found[2]);
    // The gateway runs a tool against a grant for the name the gate was given, and the gate was given `c__has_space` for a call that reaches the
    // server as `c__has space` (seen 2026-12-20, after the grants of ADR 0023 decision 11): that call is refused, not run. The gateway never offers
    // such a name (`gateway::nameable` takes letters, digits, `_` and `-`), so this is the refusal being safe, not a tool being lost.
    assert!(!found[4].1, "a name the CLI renames is not run, since the gate and the gateway name it differently: {:?}", found[4]);
}
