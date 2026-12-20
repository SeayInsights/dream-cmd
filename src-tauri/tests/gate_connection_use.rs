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
