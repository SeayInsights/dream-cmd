// The first call of an agent to a connection is the owner's to allow, whatever the profile says (ADR 0023 decision 11, work order
// 9b95afbf). The real gate with its real rules file and audit log; the record of who has been approved is a stand-in that can be
// broken. What hurts if this is wrong: a first call let through, an approval that is kept for the wrong agent or connection or
// kept when the owner said no, and an approval store that cannot be read being read as "approved".

mod support;

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use dream_command_lib::commands::audit_log::{log_path, read_log};
use dream_command_lib::gate::policy::{Capability, Decision, ProfileName, ProfileSpec};
use dream_command_lib::gate::store::{rules_path, save, Rules};
use dream_command_lib::gate::Gate;
use dream_command_lib::supervisor::approval::{ApprovalGate, ApprovalRequest, ConnectionUse, GateOutcome};
use support::Dir;

/// Who has been approved, by the session that asked (each session here is one agent).
#[derive(Default)]
struct Approved {
    pairs: Mutex<HashSet<(String, String)>>,
    broken: AtomicBool,
}

impl ConnectionUse for Approved {
    fn approved(&self, session_id: &str, connection: &str) -> Result<bool, String> {
        if self.broken.load(Ordering::SeqCst) {
            return Err("the connections file cannot be read".to_string());
        }
        Ok(self.pairs.lock().unwrap().contains(&(session_id.to_string(), connection.to_string())))
    }

    fn approve(&self, session_id: &str, connection: &str) -> Result<(), String> {
        if self.broken.load(Ordering::SeqCst) {
            return Err("the connections file cannot be written".to_string());
        }
        self.pairs.lock().unwrap().insert((session_id.to_string(), connection.to_string()));
        Ok(())
    }
}

struct World {
    app: Dir,
    gate: Gate,
    approved: Arc<Approved>,
}

impl World {
    /// A gate whose profile allows connection tools, with the record of approvals attached.
    fn new() -> World {
        let app = Dir::new();
        let custom = ProfileSpec { capabilities: [(Capability::Connections, Decision::Allow)].into_iter().collect(), unknown_tools: Decision::Deny };
        save(&rules_path(app.path()), &Rules { profile: ProfileName::Custom, custom, ..Rules::default() }).unwrap();
        let gate = Gate::new(app.path());
        let approved = Arc::new(Approved::default());
        gate.attach_connection_use(approved.clone());
        World { app, gate, approved }
    }

    fn request(session: &str, tool: &str, id: &str) -> ApprovalRequest {
        ApprovalRequest { session_id: session.to_string(), cwd: "C:/work".to_string(), request_id: id.to_string(), tool: tool.to_string() }
    }

    fn asked(&self, session: &str, tool: &str) -> GateOutcome {
        self.gate.on_request(&World::request(session, tool, "r"))
    }

    fn owner_answers(&self, session: &str, tool: &str, allow: bool) {
        self.gate.record_owner_answer(&World::request(session, tool, "r"), allow).unwrap();
    }
}

fn allowed(outcome: &GateOutcome) -> bool {
    matches!(outcome, GateOutcome::Answer { allow: true, .. })
}

const NOTION: &str = "mcp__dream-command__notion__search";
const NOTION_FETCH: &str = "mcp__dream-command__notion__fetch";
const MAIL: &str = "mcp__dream-command__mail__send";

#[test]
fn the_first_call_is_asked_even_though_the_profile_allows_and_after_the_owner_allowed_it_the_next_one_is_not() {
    let w = World::new();
    assert_eq!(w.asked("boss", NOTION), GateOutcome::AskOwner, "held");
    w.owner_answers("boss", NOTION, true);
    assert!(allowed(&w.asked("boss", NOTION)), "the owner has seen this agent use this connection");
    assert!(allowed(&w.asked("boss", NOTION_FETCH)), "another tool of the same connection");
    // what the owner allowed is that agent on that connection and nothing wider
    assert_eq!(w.asked("writer", NOTION), GateOutcome::AskOwner, "another agent");
    assert_eq!(w.asked("boss", MAIL), GateOutcome::AskOwner, "another connection");

    // the approval is on the audit log, which still verifies
    let view = read_log(&log_path(w.app.path()), None).unwrap();
    assert!(view.verification.ok);
    let approvals: Vec<_> = view.records.iter().filter(|r| r.record.what == "connection.use.approved").collect();
    assert_eq!(approvals.len(), 1);
    assert!(approvals[0].record.detail.as_deref().unwrap().contains("notion"), "{:?}", approvals[0].record.detail);
}

#[test]
fn a_no_from_the_owner_approves_nothing() {
    let w = World::new();
    assert_eq!(w.asked("boss", NOTION), GateOutcome::AskOwner);
    w.owner_answers("boss", NOTION, false);
    assert_eq!(w.asked("boss", NOTION), GateOutcome::AskOwner, "asked again");
    assert!(w.approved.pairs.lock().unwrap().is_empty());
}

#[test]
fn when_it_cannot_be_told_whether_the_agent_was_approved_the_call_is_asked_and_never_allowed() {
    // nothing attached: the connections are not open
    let app = Dir::new();
    let custom = ProfileSpec { capabilities: [(Capability::Connections, Decision::Allow)].into_iter().collect(), unknown_tools: Decision::Deny };
    save(&rules_path(app.path()), &Rules { profile: ProfileName::Custom, custom, ..Rules::default() }).unwrap();
    let unattached = Gate::new(app.path());
    assert_eq!(unattached.on_request(&World::request("boss", NOTION, "r")), GateOutcome::AskOwner);

    // attached, and the record cannot be read
    let w = World::new();
    w.approved.pairs.lock().unwrap().insert(("boss".to_string(), "notion".to_string()));
    assert!(allowed(&w.asked("boss", NOTION)));
    w.approved.broken.store(true, Ordering::SeqCst);
    assert_eq!(w.asked("boss", NOTION), GateOutcome::AskOwner, "an unreadable record is not an approval");

    // an approval that cannot be kept does not stop the owner's answer being recorded and delivered; the next call is asked again
    let w = World::new();
    w.approved.broken.store(true, Ordering::SeqCst);
    w.gate.record_owner_answer(&World::request("boss", NOTION, "r"), true).expect("the owner's answer is still recorded");
    w.approved.broken.store(false, Ordering::SeqCst);
    assert_eq!(w.asked("boss", NOTION), GateOutcome::AskOwner);
}

// finding 4 of the review of work order B: the gateway runs a connection's tool against a grant the gate issued for the call it let through
#[test]
fn a_call_the_gate_lets_through_is_granted_once_and_a_call_it_holds_or_refuses_is_granted_nothing() {
    let w = World::new();
    let grants = w.gate.call_grants().unwrap();
    // held for the owner: nothing yet, and a no from the owner leaves nothing
    assert_eq!(w.asked("boss", NOTION), GateOutcome::AskOwner);
    assert!(!grants.take("boss", "notion__search"), "a held call has no grant");
    w.owner_answers("boss", NOTION, false);
    assert!(!grants.take("boss", "notion__search"), "a no from the owner is no grant");
    // the owner's yes grants that call, for that session and tool, once
    w.owner_answers("boss", NOTION, true);
    assert!(!grants.take("writer", "notion__search"), "another session's");
    assert!(!grants.take("boss", "notion__fetch"), "another tool's");
    assert!(grants.take("boss", "notion__search"));
    assert!(!grants.take("boss", "notion__search"), "used up");
    // a call the gate allows by itself is granted too; a hand-off tool is granted nothing
    assert!(allowed(&w.asked("boss", NOTION)));
    assert!(grants.take("boss", "notion__search"));
    w.owner_answers("boss", "mcp__dream-command__send_task", true);
    assert!(!grants.take("boss", "send_task"));
    // a call the rules deny is granted nothing
    let denying = Dir::new();
    save(&rules_path(denying.path()), &Rules { profile: ProfileName::Custom, custom: ProfileSpec { capabilities: Default::default(), unknown_tools: Decision::Deny }, ..Rules::default() }).unwrap();
    let denies = Gate::new(denying.path());
    assert!(matches!(denies.on_request(&World::request("boss", NOTION, "r")), GateOutcome::Answer { allow: false, .. }));
    assert!(!denies.call_grants().unwrap().take("boss", "notion__search"));
}

#[test]
fn a_grant_is_good_for_a_minute_and_no_longer() {
    use dream_command_lib::supervisor::approval::{CallGrants, GRANT_LIFETIME};
    use std::time::Duration;
    let now = Arc::new(Mutex::new(Duration::ZERO));
    let clock = now.clone();
    let grants = CallGrants::with_clock(GRANT_LIFETIME, Box::new(move || *clock.lock().unwrap()));
    grants.issue("boss", "notion__search");
    *now.lock().unwrap() = GRANT_LIFETIME - Duration::from_secs(1);
    assert!(grants.take("boss", "notion__search"), "still good");
    grants.issue("boss", "notion__search");
    *now.lock().unwrap() = GRANT_LIFETIME * 2;
    assert!(!grants.take("boss", "notion__search"), "too old");
}

const WRITE_PR: &str = "mcp__dream-command__github-write__create_pull_request";
const WRITE_COMMENT: &str = "mcp__dream-command__github-write__add_issue_comment";

/// An owner's rule that asks about every tool of one connection, written the way the rules file would hold it.
fn ask_about_connection(w: &World, connection: &str) {
    let path = rules_path(w.app.path());
    let mut file: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    file["rules"].as_array_mut().unwrap().push(serde_json::json!({
        "id": format!("ask-{connection}"),
        "target": { "connection": connection },
        "decision": "ask",
        "scope": { "kind": "user" },
        "set_at": "2026-12-21T10:00:00Z",
        "set_by": "owner"
    }));
    std::fs::write(&path, serde_json::to_vec_pretty(&file).unwrap()).unwrap();
}

// A write token is more than a first use is worth: the owner is asked on every call of a connection they said to ask about, and a
// connection they did not is untouched.
#[test]
fn a_connection_the_owner_set_to_ask_is_asked_on_every_call_even_after_its_first_use_was_allowed() {
    let w = World::new();
    ask_about_connection(&w, "github-write");

    assert_eq!(w.asked("boss", WRITE_PR), GateOutcome::AskOwner, "the first call");
    w.owner_answers("boss", WRITE_PR, true);
    assert_eq!(w.asked("boss", WRITE_PR), GateOutcome::AskOwner, "the same call again");
    assert_eq!(w.asked("boss", WRITE_COMMENT), GateOutcome::AskOwner, "another tool of the same connection");

    // a connection the owner did not set to ask goes free once its first use was allowed
    assert_eq!(w.asked("boss", NOTION), GateOutcome::AskOwner);
    w.owner_answers("boss", NOTION, true);
    assert!(allowed(&w.asked("boss", NOTION)), "the rule is about github-write and nothing else");

    // a connection's name is one name in any case, so a rule typed in another case still asks
    let w = World::new();
    ask_about_connection(&w, "GitHub-Write");
    w.owner_answers("boss", WRITE_PR, true);
    assert_eq!(w.asked("boss", WRITE_PR), GateOutcome::AskOwner, "a rule's case does not decide whether it applies");
}


/// What the rules file holds for a profile that asks about connections (Builder's own answer), with the owner's ask rule on one of them.
fn world_where_the_profile_asks(connection: &str) -> World {
    let app = Dir::new();
    save(&rules_path(app.path()), &Rules { profile: ProfileName::Builder, ..Rules::default() }).unwrap();
    let gate = Gate::new(app.path());
    let approved = Arc::new(Approved::default());
    gate.attach_connection_use(approved.clone());
    let w = World { app, gate, approved };
    ask_about_connection(&w, connection);
    w
}

// An owner's "allow always" on one tool, or a rule that allows the whole capability, must not end the ask on a connection the owner
// said to ask about: the ask rule is the owner's word about that connection, and the allow is looser than it.
#[test]
fn an_allow_rule_does_not_end_the_ask_on_a_connection_the_owner_set_to_ask() {
    use dream_command_lib::supervisor::protocol::AlwaysScope;

    // the profile allows connections: the first-use hold turns it into an ask, and an allow-always used to loosen that
    let w = World::new();
    ask_about_connection(&w, "github-write");
    w.gate.allow_always(&World::request("boss", WRITE_PR, "r"), AlwaysScope::User).unwrap();
    assert_eq!(w.asked("boss", WRITE_PR), GateOutcome::AskOwner, "the tool the owner chose always-allow on");
    assert_eq!(w.asked("boss", WRITE_COMMENT), GateOutcome::AskOwner, "another tool of the same connection");

    // the profile asks about connections (Builder): an allow-always used to loosen that ask
    let w = world_where_the_profile_asks("github-write");
    w.gate.allow_always(&World::request("boss", WRITE_PR, "r"), AlwaysScope::User).unwrap();
    assert_eq!(w.asked("boss", WRITE_PR), GateOutcome::AskOwner, "under a profile that asks");

    // a rule that allows every connection tool is no looser than the owner's ask on this one
    let w = World::new();
    ask_about_connection(&w, "github-write");
    let path = rules_path(w.app.path());
    let mut file: serde_json::Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    file["rules"].as_array_mut().unwrap().push(serde_json::json!({
        "id": "allow-connections", "target": { "capability": "connections" }, "decision": "allow",
        "scope": { "kind": "user" }, "set_at": "2026-12-21T10:00:00Z", "set_by": "owner"
    }));
    std::fs::write(&path, serde_json::to_vec_pretty(&file).unwrap()).unwrap();
    assert_eq!(w.asked("boss", WRITE_PR), GateOutcome::AskOwner, "a capability allow");
}
