//! The approval gate held in front of each backend (work order b9e78b4d; spec SC-002 and SC-003; ADR 0012, 0015, 0019 and 0020):
//! one set of scenarios run over the Claude, Codex, and Grok backends with the same assertions, through real processes (the
//! stand-ins `claude`, `codex`, and `grok`), the real supervisor and its real log, the real gate with its real rules file, and the real
//! audit log. A tool set to Deny is refused and logged, a deleted middle record of the audit log fails the chain check, and what a
//! backend cannot make the gate hold is said by the backend and shown to be so.

mod support;

use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

use dream_command_lib::commands::audit_log::{log_path, read_log, AuditRecord};
use dream_command_lib::gate::policy::{Decision, ProfileName, Rule, Scope, Target};
use dream_command_lib::gate::store::{rules_path, save, Rules};
use dream_command_lib::gate::Gate;
use dream_command_lib::supervisor::antigravity::{AntigravityFactory, AntigravityOptions, Approvals as AntigravityApprovals};
use dream_command_lib::supervisor::backend::{BackendFactory, BackendSink, GateLimit, SessionBackend, StartSpec};
use dream_command_lib::supervisor::claude::{Approvals as ClaudeApprovals, ClaudeFactory, ClaudeOptions, Settings};
use dream_command_lib::supervisor::codex::{Approvals as CodexApprovals, CodexFactory, CodexOptions};
use dream_command_lib::supervisor::grok::{Approvals as GrokApprovals, GrokFactory, GrokOptions};
use dream_command_lib::supervisor::protocol::{Event, EventKind, SessionState};
use serde_json::json;
use support::{count, fake_agy, fake_claude, fake_codex, fake_grok, words, Dir, Rig, WAIT};

/// The stand-in `codex` is given a home of its own, so that nothing of the owner's reaches it.
fn hermetic_home() {
    static HOME: OnceLock<PathBuf> = OnceLock::new();
    HOME.get_or_init(|| {
        let home = std::env::temp_dir().join("dc-enforcement-proof-codex-home".to_string());
        std::fs::create_dir_all(&home).unwrap();
        std::fs::write(home.join("config.toml"), "model = \"configured-default\"\n").unwrap();
        std::env::set_var("CODEX_HOME", &home);
        home
    });
}

#[derive(Clone, Copy, Debug)]
enum Backend {
    Claude,
    Codex,
    Grok,
    Antigravity,
}

const BACKENDS: [Backend; 4] = [Backend::Claude, Backend::Codex, Backend::Grok, Backend::Antigravity];

impl Backend {
    fn name(self) -> &'static str {
        match self {
            Backend::Claude => "claude",
            Backend::Codex => "codex",
            Backend::Grok => "grok",
            Backend::Antigravity => "antigravity",
        }
    }

    fn session(self) -> &'static str {
        match self {
            Backend::Claude => "s1",
            Backend::Codex => "c1",
            Backend::Grok => "g1",
            Backend::Antigravity => "a1",
        }
    }

    fn factory(self) -> Arc<dyn BackendFactory> {
        match self {
            Backend::Claude => Arc::new(ClaudeFactory::new(ClaudeOptions { program: fake_claude(), approvals: ClaudeApprovals::AskHost, ..ClaudeOptions::default() })),
            Backend::Codex => {
                hermetic_home();
                Arc::new(CodexFactory::new(CodexOptions { program: fake_codex(), approvals: CodexApprovals::AskHost, ..CodexOptions::default() }))
            }
            Backend::Grok => Arc::new(GrokFactory::new(GrokOptions::with_defaults(|options| {
                options.program = fake_grok();
                options.approvals = GrokApprovals::AskHost;
            }))),
            Backend::Antigravity => Arc::new(AntigravityFactory::new(AntigravityOptions {
                program: fake_agy(),
                approvals: AntigravityApprovals::AskHost,
                ..AntigravityOptions::default()
            })),
        }
    }

    /// What the stand-in says the model was told, for a tool that was refused: the backend's own way of saying no.
    fn refused(self, tool: &str) -> String {
        match self {
            Backend::Claude => format!("refused {tool}: The owner did not allow this."),
            Backend::Codex => format!("{tool} decline "),
            Backend::Grok => format!("{tool} deny "),
            Backend::Antigravity => format!("{tool} deny "),
        }
    }

    /// And for a tool that was let through.
    fn ran(self, tool: &str) -> String {
        match self {
            Backend::Claude => format!("ran {tool} input=echo hi"),
            Backend::Codex => format!("{tool} accept "),
            Backend::Grok => format!("{tool} allow "),
            Backend::Antigravity => format!("{tool} allow "),
        }
    }
}

struct World {
    backend: Backend,
    // dropped first: the supervisor and its processes before the folders they use
    rig: Rig,
    gate: Arc<Gate>,
    app: Dir,
}

fn deny_rule(id: &str, target: Target) -> Rule {
    Rule { id: id.into(), target, decision: Decision::Deny, scope: Scope::User, set_at: "2026-12-14T10:00:00Z".into(), set_by: "owner".into() }
}

impl World {
    fn new(backend: Backend, profile: ProfileName, rules: Vec<Rule>) -> World {
        let app = Dir::new();
        save(&rules_path(app.path()), &Rules { profile, rules, ..Rules::default() }).unwrap();
        let gate = Arc::new(Gate::new(app.path()));
        let rig = Rig::with_factory(backend.factory(), Some(gate.clone()));
        rig.start_as(backend.session(), backend.name());
        World { backend, rig, gate, app }
    }

    fn audit_file(&self) -> PathBuf {
        log_path(self.app.path())
    }

    /// The audit log's records, oldest first, once it has been checked to verify.
    fn audit(&self) -> Vec<AuditRecord> {
        let view = read_log(&self.audit_file(), None).unwrap();
        assert!(view.verification.ok, "{:?}: the audit log does not verify: {:?}", self.backend, view.verification);
        let mut records: Vec<AuditRecord> = view.records.into_iter().map(|v| v.record).collect();
        records.reverse();
        records
    }

    /// The stand-in is asked to use a tool; the turn is over once the tool was run or refused.
    fn ask(&self, tool: &str) {
        self.send(&format!("ask {tool}"));
    }

    fn send(&self, text: &str) {
        self.rig.ok(json!({"type": "send_message", "session_id": self.backend.session(), "from": "owner", "text": text}));
    }

    fn turn_ended(&self, n: usize) -> Vec<Event> {
        self.rig.wait_log(self.backend.session(), "the turn to end", WAIT, |l| count(l, "turn_ended") >= n)
    }
}

/// The gate's last answer in the supervisor's log: the request, whether it allowed, by what, and whether its record could not be kept.
fn decided_of(log: &[Event]) -> (String, bool, String, bool) {
    log.iter()
        .rev()
        .find_map(|e| match &e.kind {
            EventKind::ApprovalDecided { request_id, allow, by, audit_unavailable } => Some((request_id.clone(), *allow, by.clone(), *audit_unavailable)),
            _ => None,
        })
        .expect("the gate answered")
}

/// What a denied tool leaves behind, the same for every backend: nobody was asked, the backend was told no in its own words, the
/// session is idle again, and the audit log holds the deny, written by the gate, in the session's scope, with the reason, the tool
/// and the request, and without what the tool was asked to do.
fn assert_refused_and_logged(world: &World, log: &[Event], tool: &str, reason: &str, record: usize) {
    let who = format!("{:?} {tool} denied by {reason}", world.backend);
    let (request_id, allow, by, unavailable) = decided_of(log);
    assert!(!allow && !unavailable, "{who}: allowed {allow}, audit unavailable {unavailable}");
    assert!(by.contains(reason), "{who}: decided by {by:?}");
    assert_eq!(count(log, "approval_answered"), 0, "{who}: no one was asked");
    assert!(words(log).ends_with(&world.backend.refused(tool)), "{who}: the backend was told no in its own words: {:?}", words(log));
    assert_eq!(world.rig.state(world.backend.session()), Some(SessionState::Idle), "{who}");

    let records = world.audit();
    let kept = &records[record];
    assert_eq!((kept.who.as_str(), kept.what.as_str()), ("gate", "approval.request"), "{who}");
    assert_eq!(kept.scope, format!("session:{}", world.backend.session()), "{who}");
    assert_eq!(kept.decision.as_deref(), Some("deny"), "{who}");
    let detail = kept.detail.as_deref().unwrap();
    for part in [format!("tool {tool}"), format!("request {request_id}"), reason.to_string()] {
        assert!(detail.contains(&part), "{who}: {part:?} is missing from: {detail}");
    }
}

// ---- a tool set to Deny is refused and logged, on each backend --------------------------------------------------------

#[test]
fn a_tool_that_is_denied_is_refused_and_logged() {
    for backend in BACKENDS {
        // set to Deny by the profile: the Reviewer changes nothing
        let world = World::new(backend, ProfileName::Reviewer, vec![]);
        world.ask("Edit");
        let log = world.turn_ended(1);
        assert_refused_and_logged(&world, &log, "Edit", "profile reviewer sets edit_files", 0);
        assert_eq!(world.audit().len(), 1, "{backend:?}: one decision, one record");
        assert!(world.gate.status().is_none(), "{backend:?}: the gate had nothing to complain of");

        // set to Deny by a rule: the Builder would ask the owner about a command, and the owner's rule says no
        let world = World::new(backend, ProfileName::Builder, vec![deny_rule("deny-bash", Target::Tool("Bash".into()))]);
        world.ask("Bash");
        let log = world.turn_ended(1);
        assert_refused_and_logged(&world, &log, "Bash", "deny-bash", 0);

        // and in the same world a tool nothing denies goes through, so the refusal was the rule's and not the backend's habit
        world.ask("Edit");
        let log = world.turn_ended(2);
        let (_, allow, by, _) = decided_of(&log);
        assert!(allow, "{backend:?}: {by}");
        assert!(words(&log).ends_with(&backend.ran("Edit")), "{backend:?}: {:?}", words(&log));
        let records = world.audit();
        assert_eq!(records.iter().map(|r| r.decision.as_deref().unwrap()).collect::<Vec<_>>(), vec!["deny", "allow"], "{backend:?}");
    }
}

// ---- the audit chain, on each backend ---------------------------------------------------------------------------------

#[test]
fn the_audit_chain_of_each_backend_fails_when_a_middle_record_is_deleted_and_no_backend_allows_anything_after() {
    for backend in BACKENDS {
        let world = World::new(backend, ProfileName::Builder, vec![deny_rule("deny-bash", Target::Tool("Bash".into()))]);
        world.ask("Bash");
        world.turn_ended(1);
        world.ask("Edit");
        world.turn_ended(2);
        world.ask("Bash");
        world.turn_ended(3);
        let decisions: Vec<String> = world.audit().iter().map(|r| r.decision.clone().unwrap()).collect();
        assert_eq!(decisions, vec!["deny", "allow", "deny"], "{backend:?}: three decisions, and the chain verifies");

        // spec SC-003: the middle record is deleted and the chain check fails
        let text = std::fs::read_to_string(world.audit_file()).unwrap();
        let mut lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 3, "{backend:?}");
        lines.remove(1);
        std::fs::write(world.audit_file(), format!("{}\n", lines.join("\n"))).unwrap();
        let view = read_log(&world.audit_file(), None).unwrap();
        assert!(!view.verification.ok, "{backend:?}: a log with a record missing from the middle verified");
        let broken = view.verification.broken.as_ref().expect("the chain says where it broke");
        assert_eq!(broken.line, 2, "{backend:?}: the record that followed the deleted one is where it shows ({})", broken.reason);

        // and nothing is allowed on a log that cannot vouch for itself: the backend is told no, and the decision says why
        world.ask("Edit");
        let log = world.turn_ended(4);
        let (_, allow, by, unavailable) = decided_of(&log);
        assert!(!allow, "{backend:?}: an allow that cannot be recorded was given");
        assert!(unavailable && by.contains("could not be recorded"), "{backend:?}: {by}");
        assert!(words(&log).ends_with(&backend.refused("Edit")), "{backend:?}: {:?}", words(&log));
        let why = world.gate.status().unwrap_or_else(|| panic!("{backend:?}: the gate does not say its audit log is unavailable"));
        assert!(why.contains("does not verify"), "{backend:?}: {why}");
    }
}

// ---- what the gate cannot hold, said by each backend and shown to be so ------------------------------------------------

/// A backend that has not said anything about what the gate cannot hold on it.
struct Silent;

impl BackendFactory for Silent {
    fn start(&self, _spec: &StartSpec, _sink: BackendSink) -> Result<Arc<dyn SessionBackend>, String> {
        Err("never started".to_string())
    }
}

#[test]
fn what_the_gate_cannot_hold_is_said_by_each_backend_and_is_so_for_what_the_server_does_not_ask() {
    // a backend that says nothing is not taken for one that holds everything
    assert_eq!(Silent.gate_limits().iter().map(|l| l.what).collect::<Vec<_>>(), vec!["anything"]);

    // each backend says it, in words for the owner, and the words are not the silence
    for backend in BACKENDS {
        let limits: Vec<GateLimit> = backend.factory().gate_limits();
        assert!(!limits.is_empty() && limits.iter().all(|l| l.what != "anything" && l.why.contains("ADR 00")), "{backend:?}: {limits:?}");
    }
    let codex = BACKENDS[1].factory().gate_limits();
    assert!(codex.iter().any(|l| l.what.contains("a command the server judges safe") && l.why.contains("never sees it")), "{codex:?}");
    // Claude's: with the host asked about every tool (its own hook says ask, work order e65420ef) what is left is that hook failing; when
    // nothing is asked it depends on whose settings the CLI reads
    let claude_with = |approvals, settings| ClaudeFactory::new(ClaudeOptions { program: fake_claude(), approvals, settings, ..ClaudeOptions::default() }).gate_limits();
    for settings in [Settings::Owner, Settings::Isolated] {
        let asking = claude_with(ClaudeApprovals::AskHost, settings);
        assert!(asking.len() == 1 && asking[0].what.contains("the host's own hook that makes it ask") && asking[0].why.contains("fails"), "{asking:?}");
    }
    let (owner, folder) = (claude_with(ClaudeApprovals::Refuse, Settings::Owner), claude_with(ClaudeApprovals::Refuse, Settings::Isolated));
    assert!(owner[0].what.contains("the owner's own settings") && folder[0].what.contains("a trusted folder"), "{owner:?} {folder:?}");

    // and it is so, for what the server does not ask about: a command the Codex stand-in runs without asking never reaches the gate,
    // under a rule that denies commands, and leaves no record; the same rule refuses a command the server does ask about.
    // (That a real server leaves out the commands it judges safe is what ADR 0020 says; it was not observed from one.)
    let world = World::new(Backend::Codex, ProfileName::Builder, vec![deny_rule("deny-bash", Target::Tool("Bash".into()))]);
    world.send("safe ls");
    let log = world.turn_ended(1);
    assert!(words(&log).ends_with("safe ran ls "), "the command ran: {:?}", words(&log));
    assert_eq!((count(&log, "approval_requested"), count(&log, "approval_decided")), (0, 0), "the gate was not asked");
    assert!(read_log(&world.audit_file(), None).unwrap().records.is_empty(), "and nothing was recorded");
    world.ask("Bash");
    let log = world.turn_ended(2);
    assert_refused_and_logged(&world, &log, "Bash", "deny-bash", 0);
    assert_eq!(world.audit().len(), 1, "only the command the server asked about is in the log");

    // And for Antigravity: workspace reads run without asking the host, leaving no gate record; Bash asks and is denied.
    let agy_limits = BACKENDS[3].factory().gate_limits();
    assert!(agy_limits.iter().any(|l| l.what.contains("reading files inside the workspace") && l.why.contains("never sees them")), "{agy_limits:?}");
    let agy_world = World::new(Backend::Antigravity, ProfileName::Builder, vec![deny_rule("deny-read-and-bash", Target::Tool("Bash".into()))]);
    agy_world.send("safe read.txt");
    let log = agy_world.turn_ended(1);
    assert!(words(&log).ends_with("safe read read.txt "), "{:?}", words(&log));
    assert_eq!((count(&log, "approval_requested"), count(&log, "approval_decided")), (0, 0));
    assert!(read_log(&agy_world.audit_file(), None).unwrap().records.is_empty());
    agy_world.ask("Bash");
    let log = agy_world.turn_ended(2);
    assert_refused_and_logged(&agy_world, &log, "Bash", "deny-read-and-bash", 0);
}
