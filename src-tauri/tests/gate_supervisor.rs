//! The approval gate run in front of the Claude backend (work order 8aba9518; ADR 0007, 0017, 0018 and 0019): real processes
//! (the stand-in `claude`, which asks to use whatever tool a message names), the real supervisor and its real log, the real gate
//! with its real rules file and the real audit log. The milestone's deliverable is here: a tool set to Deny is refused and logged.

mod support;

use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use dream_command_lib::commands::audit_log::{append, log_path, read_log, repair, AuditRecord, NewEntry, RepairKind};
use dream_command_lib::gate::policy::{Capability, Decision, ProfileName, Rule, Scope, Target};
use dream_command_lib::gate::store::{load, rules_path, save, Loaded, Rules};
use dream_command_lib::gate::Gate;
use dream_command_lib::supervisor::approval::{ApprovalGate, ApprovalRequest, GateOutcome};
use dream_command_lib::supervisor::claude::{Approvals, ClaudeOptions};
use dream_command_lib::supervisor::protocol::{AlwaysScope, Event, EventKind, Outcome, RejectCode, Response, SessionState};
use serde_json::json;
use support::{count, fake_claude, in_thread, wait_until, within, words, Dir, Rig, WAIT};

struct World {
    // dropped first: the supervisor and its processes before the folders they use
    rig: Rig,
    gate: Arc<Gate>,
    app: Dir,
}

impl World {
    fn new(profile: Option<ProfileName>) -> World {
        let app = Dir::new();
        if let Some(profile) = profile {
            save(&rules_path(app.path()), &Rules { profile, ..Rules::default() }).unwrap();
        }
        let gate = Arc::new(Gate::new(app.path()));
        let options = ClaudeOptions { program: fake_claude(), approvals: Approvals::AskHost, ..ClaudeOptions::default() };
        let rig = Rig::with_gate(options, gate.clone());
        World { rig, gate, app }
    }

    fn audit_file(&self) -> PathBuf {
        log_path(self.app.path())
    }

    fn rules_file(&self) -> PathBuf {
        rules_path(self.app.path())
    }

    /// The audit log's records, oldest first, once it has been checked to verify.
    fn audit(&self) -> Vec<AuditRecord> {
        let view = read_log(&self.audit_file(), None).unwrap();
        assert!(view.verification.ok, "the audit log does not verify: {:?}", view.verification);
        let mut records: Vec<AuditRecord> = view.records.into_iter().map(|v| v.record).collect();
        records.reverse();
        records
    }

    fn ask(&self, session: &str, tool: &str) {
        self.rig.ok(json!({"type": "send_message", "session_id": session, "from": "owner", "text": format!("ask {tool}")}));
    }

    fn turn_ended(&self, session: &str, n: usize) -> Vec<Event> {
        self.rig.wait_log(session, "the turn to end", WAIT, |l| count(l, "turn_ended") >= n)
    }
}

fn decided_of(log: &[Event]) -> (String, bool, String, bool) {
    log.iter()
        .rev()
        .find_map(|e| match &e.kind {
            EventKind::ApprovalDecided { request_id, allow, by, audit_unavailable } => Some((request_id.clone(), *allow, by.clone(), *audit_unavailable)),
            _ => None,
        })
        .expect("the gate answered")
}

fn break_the_audit_log(world: &World) {
    let mut text = std::fs::read(world.audit_file()).unwrap_or_default();
    text.extend_from_slice(b"this line is not a record\n");
    std::fs::create_dir_all(world.audit_file().parent().unwrap()).unwrap();
    std::fs::write(world.audit_file(), text).unwrap();
}

// ---- the deliverable: a tool set to Deny is refused and logged -------------------------------------------------------

#[test]
fn a_tool_the_profile_denies_is_refused_without_asking_anyone_and_is_in_the_audit_log() {
    let world = World::new(None); // no rules file: the Reviewer
    world.rig.start("s1");
    world.ask("s1", "Edit");
    let log = world.turn_ended("s1", 1);
    let (request_id, allow, by, unavailable) = decided_of(&log);
    assert_eq!((request_id.as_str(), allow, unavailable), ("fake-req-1", false, false));
    assert_eq!(by, "profile reviewer sets edit_files");
    assert_eq!(count(&log, "approval_answered"), 0, "no one was asked");
    assert_eq!(words(&log), "refused Edit: The owner did not allow this.", "the model was told it was refused, and the tool did not run");
    assert_eq!(world.rig.state("s1"), Some(SessionState::Idle));

    let records = world.audit();
    assert_eq!(records.len(), 1);
    let record = &records[0];
    assert_eq!((record.who.as_str(), record.what.as_str(), record.scope.as_str()), ("gate", "approval.request", "session:s1"));
    assert_eq!(record.decision.as_deref(), Some("deny"));
    let detail = record.detail.as_deref().unwrap();
    for part in ["tool Edit", "request fake-req-1", "profile reviewer sets edit_files"] {
        assert!(detail.contains(part), "{part} is missing from: {detail}");
    }
    assert!(!detail.contains("echo hi"), "the tool's input is not in the record");
    assert!(world.gate.status().is_none());
}

#[test]
fn a_tool_the_profile_allows_runs_and_the_decision_is_recorded_before_it_is_delivered() {
    let world = World::new(Some(ProfileName::Builder));
    world.rig.start("s1");
    world.ask("s1", "Edit");
    let log = world.turn_ended("s1", 1);
    let (_, allow, by, unavailable) = decided_of(&log);
    assert_eq!((allow, unavailable), (true, false));
    assert_eq!(by, "profile builder sets edit_files");
    assert_eq!(words(&log), "ran Edit input=echo hi");
    // by the time the supervisor's own log has the answer, the audit log has the record
    let records = world.audit();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].decision.as_deref(), Some("allow"));
}

#[test]
fn a_tool_the_profile_asks_about_waits_for_the_owner_and_the_owner_s_answer_is_recorded_too() {
    let world = World::new(Some(ProfileName::Builder));
    world.rig.start("s1");
    world.ask("s1", "Bash");
    world.rig.wait_log("s1", "the request", WAIT, |l| count(l, "approval_requested") == 1);
    wait_until("the ask to be recorded", WAIT, || read_log(&world.audit_file(), None).map(|v| v.total).unwrap_or(0) == 1);
    assert_eq!(world.rig.state("s1"), Some(SessionState::WaitingApproval));
    assert_eq!(count(&world.rig.log("s1"), "approval_decided"), 0);
    world.rig.ok(json!({"type": "answer_approval", "session_id": "s1", "request_id": "fake-req-1", "allow": true}));
    let log = world.turn_ended("s1", 1);
    assert_eq!(words(&log), "ran Bash input=echo hi");
    let records = world.audit();
    assert_eq!(records.iter().map(|r| (r.who.as_str(), r.what.as_str(), r.decision.clone().unwrap_or_default())).collect::<Vec<_>>(), [
        ("gate", "approval.request", "ask".to_string()),
        ("owner", "approval.answer", "allow".to_string()),
    ]);
    assert_eq!(records[1].scope, "session:s1", "the record says which session the owner answered for");
    assert!(records[1].detail.as_deref().unwrap().contains("request fake-req-1"));
}

#[test]
fn an_owner_s_deny_is_recorded_as_a_deny_and_an_answer_to_a_request_that_is_not_waiting_is_not_recorded() {
    let world = World::new(Some(ProfileName::Builder));
    world.rig.start("s1");
    world.ask("s1", "Bash");
    world.rig.wait_log("s1", "the request", WAIT, |l| count(l, "approval_requested") == 1);
    wait_until("the ask to be recorded", WAIT, || world.audit().len() == 1);
    let (code, _) = world.rig.refused(json!({"type": "answer_approval", "session_id": "s1", "request_id": "some-other-request", "allow": false}));
    assert_eq!(code, RejectCode::WrongState);
    assert_eq!(world.audit().len(), 1, "nothing was recorded for a request that was not waiting");
    world.rig.ok(json!({"type": "answer_approval", "session_id": "s1", "request_id": "fake-req-1", "allow": false}));
    world.turn_ended("s1", 1);
    let records = world.audit();
    assert_eq!(records.len(), 2);
    assert_eq!((records[1].who.as_str(), records[1].what.as_str(), records[1].decision.as_deref()), ("owner", "approval.answer", Some("deny")));
}

// ---- allow always, with its scope ----------------------------------------------------------------------------------

fn allow_always(world: &World, session: &str, scope: &str) {
    world.rig.wait_log(session, "the request", WAIT, |l| count(l, "approval_requested") == 1);
    world.rig.ok(json!({"type": "allow_always", "session_id": session, "request_id": "fake-req-1", "scope": scope}));
    let log = world.turn_ended(session, 1);
    // the answer is an allow, in the session's log and as far as the tool: it ran with the input it was asked with
    let answered: Vec<bool> = log.iter().filter_map(|e| if let EventKind::ApprovalAnswered { allow, .. } = &e.kind { Some(*allow) } else { None }).collect();
    assert_eq!(answered, [true], "one answer, and it allows");
    assert_eq!(words(&log), "ran Bash input=echo hi", "the backend was told yes");
}

fn start_in(world: &World, session: &str, cwd: &str) {
    world.rig.ok(json!({"type": "start_session", "session_id": session, "backend": "claude", "cwd": cwd}));
}

#[test]
fn allow_always_for_a_project_is_kept_in_the_file_recorded_with_its_scope_and_covers_that_folder_only() {
    let world = World::new(Some(ProfileName::Builder));
    world.rig.start("s1");
    world.ask("s1", "Bash");
    allow_always(&world, "s1", "project");

    let Loaded::Ok(rules) = load(&world.rules_file()) else { panic!("the file is not usable") };
    assert_eq!(rules.rules.len(), 1);
    let kept = &rules.rules[0];
    assert_eq!((&kept.target, kept.decision, &kept.scope), (&Target::Tool("Bash".into()), Decision::Allow, &Scope::Project(world.rig.work_text())));
    assert_eq!(kept.set_by, "owner");
    let records = world.audit();
    let change = records.iter().find(|r| r.what == "policy.change").expect("the rule is in the audit log");
    // the answer that went with it is recorded too, as an allow, for the session it was for
    let answer = records.iter().find(|r| r.what == "approval.answer").expect("the owner's answer is in the audit log");
    assert_eq!((answer.who.as_str(), answer.scope.as_str(), answer.decision.as_deref()), ("owner", "session:s1", Some("allow")));
    assert_eq!((change.who.as_str(), change.scope.clone(), change.decision.as_deref()), ("owner", format!("project:{}", world.rig.work_text()), Some("allow")));
    assert!(change.detail.as_deref().unwrap().contains(&kept.id));

    // the same folder: decided by the rule, no one is asked
    world.rig.start("s2");
    world.ask("s2", "Bash");
    let log = world.turn_ended("s2", 1);
    let (_, allow, by, _) = decided_of(&log);
    assert!(allow && by.starts_with(&format!("rule {}", kept.id)), "{by}");
    // another folder: asked again
    let other = format!("{}/sub", world.rig.work_text());
    std::fs::create_dir_all(&other).unwrap();
    start_in(&world, "s3", &other);
    world.ask("s3", "Bash");
    world.rig.wait_log("s3", "the request", WAIT, |l| count(l, "approval_requested") == 1);
    wait_until("the ask to be recorded", WAIT, || world.audit().iter().any(|r| r.scope == "session:s3"));
    assert_eq!(world.rig.state("s3"), Some(SessionState::WaitingApproval));
}

#[test]
fn allow_always_for_a_session_is_not_written_to_the_file_and_covers_that_session_only() {
    let world = World::new(Some(ProfileName::Builder));
    world.rig.start("s1");
    world.ask("s1", "Bash");
    allow_always(&world, "s1", "session");
    let Loaded::Ok(rules) = load(&world.rules_file()) else { panic!("the file is not usable") };
    assert!(rules.rules.is_empty(), "a session's rule is not kept");
    world.ask("s1", "Bash");
    let log = world.turn_ended("s1", 2);
    assert!(decided_of(&log).1, "the same session is not asked again");
    world.rig.start("s2");
    world.ask("s2", "Bash");
    world.rig.wait_log("s2", "the request", WAIT, |l| count(l, "approval_requested") == 1);
    wait_until("the ask to be recorded", WAIT, || world.audit().iter().any(|r| r.scope == "session:s2"));
    assert_eq!(world.rig.state("s2"), Some(SessionState::WaitingApproval), "another session is asked");
    let change = world.audit().into_iter().find(|r| r.what == "policy.change").unwrap();
    assert_eq!(change.scope, "session:s1");
}

#[test]
fn allow_always_for_the_user_covers_every_folder() {
    let world = World::new(Some(ProfileName::Builder));
    world.rig.start("s1");
    world.ask("s1", "Bash");
    allow_always(&world, "s1", "user");
    let other = format!("{}/elsewhere", world.rig.work_text());
    std::fs::create_dir_all(&other).unwrap();
    start_in(&world, "s2", &other);
    world.ask("s2", "Bash");
    assert!(decided_of(&world.turn_ended("s2", 1)).1);
    let change = world.audit().into_iter().find(|r| r.what == "policy.change").unwrap();
    assert_eq!(change.scope, "user");
}

#[test]
fn allow_always_does_not_open_what_the_profile_denies_and_a_deny_rule_still_wins() {
    let world = World::new(None); // the Reviewer denies Edit
    let rules = Rules {
        rules: vec![
            Rule { id: "edit-ok".into(), target: Target::Tool("Edit".into()), decision: Decision::Allow, scope: Scope::User, set_at: "2026-12-04T10:00:00Z".into(), set_by: "owner".into() },
            Rule { id: "no-bash".into(), target: Target::Capability(Capability::RunCommands), decision: Decision::Deny, scope: Scope::User, set_at: "2026-12-04T10:00:00Z".into(), set_by: "owner".into() },
        ],
        ..Rules::default()
    };
    save(&world.rules_file(), &rules).unwrap();
    world.rig.start("s1");
    world.ask("s1", "Edit");
    let log = world.turn_ended("s1", 1);
    assert_eq!(decided_of(&log).1, false);
    world.ask("s1", "Bash");
    let log = world.turn_ended("s1", 2);
    let (_, allow, by, _) = decided_of(&log);
    assert!(!allow && by.starts_with("rule no-bash"), "{by}");
}

#[test]
fn an_allow_always_for_a_project_or_the_user_is_not_made_against_a_rules_file_that_cannot_be_read() {
    let world = World::new(None);
    std::fs::create_dir_all(world.rules_file().parent().unwrap()).unwrap();
    std::fs::write(world.rules_file(), "{ not json").unwrap();
    let request = ApprovalRequest { session_id: "s1".into(), cwd: "C:/work/app".into(), request_id: "r1".into(), tool: "Bash".into() };
    for scope in [AlwaysScope::Project, AlwaysScope::User] {
        let error = world.gate.allow_always(&request, scope).unwrap_err();
        assert!(error.contains("rules file is unusable") && error.contains("nothing was kept"), "{error}");
    }
    assert_eq!(std::fs::read_to_string(world.rules_file()).unwrap(), "{ not json", "the file is as it was");
    assert!(read_log(&world.audit_file(), None).unwrap().total == 0, "nothing was recorded for a rule that was not made");
    // and nothing was kept in memory in its place: once the file is mended, Bash is still asked about
    std::fs::write(world.rules_file(), serde_json::to_string(&Rules { profile: ProfileName::Builder, ..Rules::default() }).unwrap()).unwrap();
    assert_eq!(world.gate.verdict(&request).decision, Decision::Ask);
}

#[test]
fn an_allow_always_adds_its_one_rule_and_changes_nothing_else_in_the_file() {
    use dream_command_lib::gate::policy::{ProfileSpec, Rule as PolicyRule};
    let world = World::new(None);
    // with an agent_tools entry: a profile read without one has it filled in as an ask, so a profile kept without it would not read back as it was
    let custom = ProfileSpec { capabilities: [(Capability::ReadFiles, Decision::Allow), (Capability::GitPush, Decision::Deny), (Capability::AgentTools, Decision::Deny), (Capability::Handoffs, Decision::Deny)].into_iter().collect(), unknown_tools: Decision::Ask };
    let existing: Vec<PolicyRule> = vec![
        Rule { id: "keep-deny".into(), target: Target::Tool("Edit".into()), decision: Decision::Deny, scope: Scope::User, set_at: "2026-12-04T10:00:00Z".into(), set_by: "owner".into() },
        Rule { id: "keep-ask".into(), target: Target::Capability(Capability::Network), decision: Decision::Ask, scope: Scope::Project("C:/other".into()), set_at: "2026-12-04T10:01:00Z".into(), set_by: "owner".into() },
    ];
    let before = Rules { profile: ProfileName::Custom, custom: custom.clone(), rules: existing.clone(), ..Rules::default() };
    save(&world.rules_file(), &before).unwrap();
    let request = ApprovalRequest { session_id: "s1".into(), cwd: "C:/work/app".into(), request_id: "r1".into(), tool: "Bash".into() };
    world.gate.allow_always(&request, AlwaysScope::Project).unwrap();
    let Loaded::Ok(after) = load(&world.rules_file()) else { panic!("the file is not usable") };
    assert_eq!(after.profile, ProfileName::Custom, "the profile in use is not changed");
    assert_eq!(after.custom, custom, "the custom profile is not changed");
    assert_eq!(&after.rules[..2], &existing[..], "the rules there were are kept, in their order");
    assert_eq!(after.rules.len(), 3);
    assert_eq!((&after.rules[2].target, after.rules[2].decision), (&Target::Tool("Bash".into()), Decision::Allow));
}

#[test]
fn an_allow_always_with_no_rules_file_yet_makes_the_file_with_the_reviewer_and_its_one_rule() {
    let world = World::new(None);
    assert!(!world.rules_file().exists());
    let request = ApprovalRequest { session_id: "s1".into(), cwd: "C:/work/app".into(), request_id: "r1".into(), tool: "Bash".into() };
    world.gate.allow_always(&request, AlwaysScope::User).unwrap();
    let Loaded::Ok(after) = load(&world.rules_file()) else { panic!("the file is not usable") };
    assert_eq!(after.profile, ProfileName::Reviewer);
    assert_eq!(after.rules.len(), 1);
    assert_eq!((&after.rules[0].target, &after.rules[0].scope), (&Target::Tool("Bash".into()), &Scope::User));
    assert_eq!(world.audit().iter().filter(|r| r.what == "policy.change").count(), 1);
}

#[test]
fn a_session_s_allow_always_that_cannot_be_recorded_is_not_kept_even_after_the_log_is_repaired() {
    let world = World::new(Some(ProfileName::Builder));
    let request = ApprovalRequest { session_id: "s1".into(), cwd: "C:/work/app".into(), request_id: "r1".into(), tool: "Bash".into() };
    break_the_audit_log(&world);
    let error = world.gate.allow_always(&request, AlwaysScope::Session).unwrap_err();
    assert!(error.contains("nothing was kept"), "{error}");
    assert_eq!(world.gate.verdict(&request).decision, Decision::Ask, "not kept");
    repair(&world.audit_file(), "2026-12-04T15:00:00Z").unwrap();
    assert_eq!(world.gate.verdict(&request).decision, Decision::Ask, "and not in force once the log works again");
    assert!(world.audit().iter().all(|r| r.what != "policy.change"), "nothing was recorded for a rule that was not made");
}

/// An approval is waiting and then stops waiting: the owner's choice for it is refused, and nothing is recorded or kept for a choice that was not given.
fn stale_choice_leaves_nothing(how: &str) {
    let world = World::new(Some(ProfileName::Builder));
    world.rig.start("s1");
    match how {
        // the turn ends with the request outstanding and no withdrawal of it (the stand-in's `ask-abort`)
        "turn ended" => {
            world.rig.ok(json!({"type": "send_message", "session_id": "s1", "from": "owner", "text": "ask-abort"}));
            world.rig.wait_log("s1", "the turn to end", WAIT, |l| count(l, "approval_requested") == 1 && count(l, "turn_ended") == 1);
            assert_eq!(count(&world.rig.log("s1"), "approval_withdrawn"), 0, "no withdrawal came: only the end of the turn");
        }
        // the process ends while the request waits: the session is set aside (suspended) and nothing waits any more
        "backend failed" => {
            world.rig.ok(json!({"type": "send_message", "session_id": "s1", "from": "owner", "text": "ask-exit"}));
            world.rig.wait_log("s1", "the backend to fail", WAIT, |l| count(l, "approval_requested") == 1 && count(l, "backend_failed") == 1);
        }
        _ => {
            world.ask("s1", "Bash");
            world.rig.wait_log("s1", "the request", WAIT, |l| count(l, "approval_requested") == 1);
            world.rig.ok(json!({"type": "end", "session_id": "s1"}));
        }
    }
    wait_until("the ask to be recorded", WAIT, || !world.audit().is_empty());
    let (code, message) = world.rig.refused(json!({"type": "allow_always", "session_id": "s1", "request_id": "fake-req-1", "scope": "user"}));
    assert_eq!(code, RejectCode::WrongState, "{how}: {message}");
    let (code, _) = world.rig.refused(json!({"type": "answer_approval", "session_id": "s1", "request_id": "fake-req-1", "allow": true}));
    assert_eq!(code, RejectCode::WrongState, "{how}");
    let Loaded::Ok(rules) = load(&world.rules_file()) else { panic!("the file is not usable") };
    assert!(rules.rules.is_empty(), "{how}: no rule was kept for a choice that was not given");
    assert!(world.audit().iter().all(|r| r.what != "policy.change" && r.what != "approval.answer"), "{how}: nothing was recorded for it");
}

#[test]
fn an_allow_always_for_a_request_whose_turn_has_ended_is_refused_and_leaves_no_rule_and_no_record() {
    stale_choice_leaves_nothing("turn ended");
}

#[test]
fn an_allow_always_for_a_request_whose_backend_failed_is_refused_and_leaves_no_rule_and_no_record() {
    stale_choice_leaves_nothing("backend failed");
}

#[test]
fn an_allow_always_for_a_request_of_a_session_that_has_ended_is_refused_and_leaves_no_rule_and_no_record() {
    stale_choice_leaves_nothing("session ended");
}

#[test]
fn an_allow_always_that_cannot_be_saved_says_so_and_leaves_a_record_that_it_was_not_kept() {
    let world = World::new(Some(ProfileName::Builder));
    // a folder stands where the new file of the rules would be written, so the write fails
    std::fs::create_dir_all(world.rules_file().with_file_name("rules.json.saving")).unwrap();
    let before = std::fs::read(world.rules_file()).unwrap();
    let request = ApprovalRequest { session_id: "s1".into(), cwd: "C:/work/app".into(), request_id: "r1".into(), tool: "Bash".into() };
    let error = world.gate.allow_always(&request, AlwaysScope::Project).unwrap_err();
    assert!(error.contains("not saved"), "{error}");
    assert_eq!(std::fs::read(world.rules_file()).unwrap(), before, "the file is as it was");
    let records = world.audit();
    assert_eq!(records.iter().map(|r| r.what.as_str()).collect::<Vec<_>>(), ["policy.change", "policy.change.failed"]);
    assert!(records[1].detail.as_deref().unwrap().contains("was recorded but not kept"), "{:?}", records[1].detail);
    assert_eq!(world.gate.verdict(&request).decision, Decision::Ask, "the rule is not in force");
}

#[test]
fn a_gate_s_answer_that_comes_after_the_session_started_again_is_not_given_to_the_new_start_s_request() {
    let (rig, release, asked) = held_rig();
    rig.start("s1");
    rig.ok(json!({"type": "send_message", "session_id": "s1", "from": "owner", "text": "ask Bash"}));
    let first = asked.recv_timeout(WAIT).unwrap();
    assert_eq!(first.request_id, "fake-req-1");
    // the turn is interrupted, the session suspended and resumed: a new process, whose first request has the same id
    rig.ok(json!({"type": "interrupt", "session_id": "s1"}));
    rig.wait_log("s1", "the turn to end", WAIT, |l| count(l, "turn_ended") == 1);
    rig.ok(json!({"type": "suspend", "session_id": "s1"}));
    rig.ok(json!({"type": "resume", "session_id": "s1"}));
    rig.ok(json!({"type": "send_message", "session_id": "s1", "from": "owner", "text": "ask Bash"}));
    rig.wait_log("s1", "the new request", WAIT, |l| count(l, "approval_requested") == 2);
    assert_eq!(rig.state("s1"), Some(SessionState::WaitingApproval));
    // the first start's gate answers now, late: its answer is not for this request
    release.send(GateOutcome::Answer { allow: true, by: "late answer of the first start".into(), audit_unavailable: None }).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(400));
    let log = rig.log("s1");
    assert_eq!(count(&log, "approval_decided"), 0, "{:?}", support::types(&log));
    assert_eq!(rig.state("s1"), Some(SessionState::WaitingApproval));
    // the new request is asked about in its own right and can be answered by the gate for it
    asked.recv_timeout(WAIT).expect("the gate is asked about the new request");
    release.send(GateOutcome::Answer { allow: false, by: "answer for the new request".into(), audit_unavailable: None }).unwrap();
    let log = rig.wait_log("s1", "the answer for the new request", WAIT, |l| count(l, "approval_decided") == 1);
    assert!(matches!(log.iter().rev().find_map(|e| if let EventKind::ApprovalDecided { by, .. } = &e.kind { Some(by.clone()) } else { None }), Some(by) if by == "answer for the new request"));
}

// ---- a decision that cannot be recorded --------------------------------------------------------------------------

#[test]
fn an_allow_that_cannot_be_recorded_is_refused_and_says_the_audit_log_is_unavailable_and_a_repair_gets_it_going_again() {
    let world = World::new(Some(ProfileName::Builder));
    world.rig.start("s1");
    world.ask("s1", "Edit");
    world.turn_ended("s1", 1);
    break_the_audit_log(&world);

    world.ask("s1", "Edit");
    let log = world.turn_ended("s1", 2);
    let (_, allow, by, unavailable) = decided_of(&log);
    assert!(!allow, "an allow that cannot be recorded is not given");
    assert!(unavailable, "and it says why, as data, not only in words: {by}");
    assert!(by.contains("could not be recorded"), "{by}");
    assert!(words(&log).ends_with("refused Edit: The owner did not allow this."));
    let why = world.gate.status().expect("the gate says its audit log is unavailable");
    assert!(why.contains("does not verify"), "{why}");

    // the owner repairs the log; agents carry on
    let done = repair(&world.audit_file(), "2026-12-04T15:00:00Z").unwrap();
    assert_eq!(done.kind, RepairKind::BrokenChain);
    world.ask("s1", "Edit");
    let log = world.turn_ended("s1", 3);
    let (_, allow, _, unavailable) = decided_of(&log);
    assert!(allow && !unavailable);
    assert!(world.gate.status().is_none());
    let records = world.audit();
    assert_eq!(records[0].what, "audit log repaired");
    assert_eq!(records.last().unwrap().decision.as_deref(), Some("allow"));
}

#[test]
fn an_unfinished_last_line_stops_the_agents_until_it_is_repaired_and_the_repair_loses_nothing() {
    let world = World::new(Some(ProfileName::Builder));
    world.rig.start("s1");
    world.ask("s1", "Edit");
    world.turn_ended("s1", 1);
    let mut bytes = std::fs::read(world.audit_file()).unwrap();
    bytes.extend_from_slice(b"{\"seq\":1,\"at\":\"2026-12-04T1");
    std::fs::write(world.audit_file(), &bytes).unwrap();

    world.ask("s1", "Edit");
    let log = world.turn_ended("s1", 2);
    let (_, allow, _, unavailable) = decided_of(&log);
    assert!(!allow && unavailable);
    assert!(world.gate.status().unwrap().contains("not complete"));

    let done = repair(&world.audit_file(), "2026-12-04T15:00:00Z").unwrap();
    assert_eq!(done.kind, RepairKind::UnfinishedLine);
    assert_eq!(std::fs::read(world.audit_file().with_file_name(&done.kept_file)).unwrap(), b"{\"seq\":1,\"at\":\"2026-12-04T1");
    world.ask("s1", "Edit");
    assert!(decided_of(&world.turn_ended("s1", 3)).1);
}

#[test]
fn a_deny_is_never_failed_open_when_it_cannot_be_recorded() {
    let world = World::new(None); // the Reviewer denies Edit
    break_the_audit_log(&world);
    world.rig.start("s1");
    world.ask("s1", "Edit");
    let log = world.turn_ended("s1", 1);
    let (_, allow, by, unavailable) = decided_of(&log);
    assert!(!allow, "{by}");
    assert!(unavailable, "and it says it could not be recorded");
    assert_eq!(by, "profile reviewer sets edit_files", "the reason is still the rule's, the log being unavailable is a separate field");
    assert_eq!(words(&log), "refused Edit: The owner did not allow this.");
}

#[test]
fn an_ask_that_cannot_be_recorded_is_refused_and_does_not_wait_for_an_owner_who_could_not_be_recorded() {
    let world = World::new(Some(ProfileName::Builder));
    break_the_audit_log(&world);
    world.rig.start("s1");
    world.ask("s1", "Bash");
    let (_, allow, _, unavailable) = decided_of(&world.turn_ended("s1", 1));
    assert!(!allow && unavailable);
}

#[test]
fn an_owner_s_allow_that_cannot_be_recorded_is_refused_and_the_approval_keeps_waiting_but_a_deny_goes_through() {
    let world = World::new(Some(ProfileName::Builder));
    world.rig.start("s1");
    world.ask("s1", "Bash");
    world.rig.wait_log("s1", "the request", WAIT, |l| count(l, "approval_requested") == 1);
    wait_until("the ask to be recorded", WAIT, || world.audit().len() == 1);
    break_the_audit_log(&world);

    let (code, message) = world.rig.refused(json!({"type": "answer_approval", "session_id": "s1", "request_id": "fake-req-1", "allow": true}));
    assert_eq!(code, RejectCode::LogUnavailable);
    assert!(message.contains("audit log is unavailable") && message.contains("keeps waiting"), "{message}");
    assert_eq!(world.rig.state("s1"), Some(SessionState::WaitingApproval));
    let (code, _) = world.rig.refused(json!({"type": "allow_always", "session_id": "s1", "request_id": "fake-req-1", "scope": "user"}));
    assert_eq!(code, RejectCode::LogUnavailable);
    let Loaded::Ok(rules) = load(&world.rules_file()) else { panic!("the file is not usable") };
    assert!(rules.rules.is_empty(), "a rule that could not be recorded was not kept");
    assert_eq!(world.rig.state("s1"), Some(SessionState::WaitingApproval));

    world.rig.ok(json!({"type": "answer_approval", "session_id": "s1", "request_id": "fake-req-1", "allow": false}));
    let log = world.turn_ended("s1", 1);
    assert_eq!(words(&log), "refused Bash: The owner did not allow this.");
}

// ---- the rules file ------------------------------------------------------------------------------------------------

#[test]
fn a_rules_file_that_cannot_be_understood_denies_everything_and_says_so_in_the_record() {
    let world = World::new(None);
    std::fs::create_dir_all(world.rules_file().parent().unwrap()).unwrap();
    std::fs::write(world.rules_file(), "{ this is not json").unwrap();
    world.rig.start("s1");
    world.ask("s1", "Read"); // the Reviewer would allow this
    let log = world.turn_ended("s1", 1);
    let (_, allow, by, unavailable) = decided_of(&log);
    assert!(!allow && !unavailable);
    assert!(by.contains("rules file is unusable"), "{by}");
    assert_eq!(world.audit()[0].decision.as_deref(), Some("deny"));
    // the owner mends it, and the very next request is decided by the profile again
    std::fs::write(world.rules_file(), serde_json::to_string(&Rules::default()).unwrap()).unwrap();
    world.ask("s1", "Read");
    assert!(decided_of(&world.turn_ended("s1", 2)).1);
}

// ---- the supervisor's side of the contract -------------------------------------------------------------------------

/// A gate that decides when the test says so, to show what the supervisor does while the gate has not answered.
struct Held {
    release: Mutex<Receiver<GateOutcome>>,
    asked: Sender<ApprovalRequest>,
}

impl ApprovalGate for Held {
    fn on_request(&self, request: &ApprovalRequest) -> GateOutcome {
        self.asked.send(request.clone()).unwrap();
        self.release.lock().unwrap().recv().unwrap()
    }

    fn record_owner_answer(&self, _: &ApprovalRequest, _: bool) -> Result<(), String> {
        Ok(())
    }

    fn allow_always(&self, _: &ApprovalRequest, _: AlwaysScope) -> Result<(), String> {
        Ok(())
    }
}

fn held_rig() -> (Rig, Sender<GateOutcome>, Receiver<ApprovalRequest>) {
    let (release_tx, release_rx) = channel();
    let (asked_tx, asked_rx) = channel();
    let gate = Arc::new(Held { release: Mutex::new(release_rx), asked: asked_tx });
    let options = ClaudeOptions { program: fake_claude(), approvals: Approvals::AskHost, ..ClaudeOptions::default() };
    (Rig::with_gate(options, gate), release_tx, asked_rx)
}

#[test]
fn nothing_is_answered_while_the_gate_has_not_decided_and_the_gate_is_told_the_session_the_folder_the_tool_and_the_request() {
    let (rig, release, asked) = held_rig();
    rig.start("s1");
    rig.ok(json!({"type": "send_message", "session_id": "s1", "from": "owner", "text": "ask Bash"}));
    let request = asked.recv_timeout(WAIT).expect("the gate was asked");
    assert_eq!(request, ApprovalRequest { session_id: "s1".into(), cwd: rig.work_text(), request_id: "fake-req-1".into(), tool: "Bash".into() });
    std::thread::sleep(std::time::Duration::from_millis(300));
    let log = rig.log("s1");
    assert_eq!((count(&log, "approval_requested"), count(&log, "approval_decided")), (1, 0));
    assert_eq!(rig.state("s1"), Some(SessionState::WaitingApproval));
    release.send(GateOutcome::Answer { allow: true, by: "test".into(), audit_unavailable: None }).unwrap();
    let log = rig.wait_log("s1", "the turn to end", WAIT, |l| count(l, "turn_ended") == 1);
    assert_eq!(words(&log), "ran Bash input=echo hi");
}

#[test]
fn a_gate_that_leaves_it_to_the_owner_leaves_the_request_waiting() {
    let (rig, release, asked) = held_rig();
    rig.start("s1");
    rig.ok(json!({"type": "send_message", "session_id": "s1", "from": "owner", "text": "ask Bash"}));
    asked.recv_timeout(WAIT).unwrap();
    release.send(GateOutcome::AskOwner).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert_eq!(rig.state("s1"), Some(SessionState::WaitingApproval));
    rig.ok(json!({"type": "answer_approval", "session_id": "s1", "request_id": "fake-req-1", "allow": false}));
    let log = rig.wait_log("s1", "the turn to end", WAIT, |l| count(l, "turn_ended") == 1);
    assert_eq!(words(&log), "refused Bash: The owner did not allow this.");
}

/// A gate that leaves every request to the owner and answers the owner's calls as the test says.
struct Scripted {
    keeps_rule: Result<(), String>,
    records_answer: Result<(), String>,
}

impl ApprovalGate for Scripted {
    fn on_request(&self, _: &ApprovalRequest) -> GateOutcome {
        GateOutcome::AskOwner
    }

    fn record_owner_answer(&self, _: &ApprovalRequest, _: bool) -> Result<(), String> {
        self.records_answer.clone()
    }

    fn allow_always(&self, _: &ApprovalRequest, _: AlwaysScope) -> Result<(), String> {
        self.keeps_rule.clone()
    }
}

fn waiting_with(gate: Scripted) -> Rig {
    let options = ClaudeOptions { program: fake_claude(), approvals: Approvals::AskHost, ..ClaudeOptions::default() };
    let rig = Rig::with_gate(options, Arc::new(gate));
    rig.start("s1");
    rig.ok(json!({"type": "send_message", "session_id": "s1", "from": "owner", "text": "ask Bash"}));
    rig.wait_log("s1", "the request", WAIT, |l| count(l, "approval_requested") == 1);
    rig
}

#[test]
fn an_allow_always_that_the_gate_could_not_keep_does_not_allow_the_request() {
    let rig = waiting_with(Scripted { keeps_rule: Err("the file is read-only".into()), records_answer: Ok(()) });
    let (code, message) = rig.refused(json!({"type": "allow_always", "session_id": "s1", "request_id": "fake-req-1", "scope": "project"}));
    assert_eq!(code, RejectCode::LogUnavailable);
    assert!(message.contains("rule was not kept") && message.contains("read-only") && message.contains("keeps waiting"), "{message}");
    assert_eq!(rig.state("s1"), Some(SessionState::WaitingApproval));
    assert_eq!(count(&rig.log("s1"), "approval_answered"), 0);
}

#[test]
fn an_allow_always_whose_answer_could_not_be_recorded_is_not_delivered_and_the_request_keeps_waiting() {
    let rig = waiting_with(Scripted { keeps_rule: Ok(()), records_answer: Err("the disk is full".into()) });
    let (code, message) = rig.refused(json!({"type": "allow_always", "session_id": "s1", "request_id": "fake-req-1", "scope": "project"}));
    assert_eq!(code, RejectCode::LogUnavailable);
    assert!(message.contains("rule was kept") && message.contains("disk is full") && message.contains("keeps waiting"), "{message}");
    assert_eq!(rig.state("s1"), Some(SessionState::WaitingApproval));
    assert_eq!(count(&rig.log("s1"), "approval_answered"), 0);
}

#[test]
fn a_gate_that_breaks_cannot_approve_anything_the_request_waits_for_the_owner() {
    struct Broken;
    impl ApprovalGate for Broken {
        fn on_request(&self, _: &ApprovalRequest) -> GateOutcome {
            panic!("the gate broke");
        }
        fn record_owner_answer(&self, _: &ApprovalRequest, _: bool) -> Result<(), String> {
            Ok(())
        }
        fn allow_always(&self, _: &ApprovalRequest, _: AlwaysScope) -> Result<(), String> {
            Ok(())
        }
    }
    let options = ClaudeOptions { program: fake_claude(), approvals: Approvals::AskHost, ..ClaudeOptions::default() };
    let rig = Rig::with_gate(options, Arc::new(Broken));
    rig.start("s1");
    rig.ok(json!({"type": "send_message", "session_id": "s1", "from": "owner", "text": "ask Bash"}));
    rig.wait_log("s1", "the request", WAIT, |l| count(l, "approval_requested") == 1);
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert_eq!(rig.state("s1"), Some(SessionState::WaitingApproval));
    assert_eq!(count(&rig.log("s1"), "approval_decided"), 0);
}

#[test]
fn a_gate_s_answer_for_a_session_that_has_since_ended_is_not_delivered() {
    let (rig, release, asked) = held_rig();
    rig.start("s1");
    rig.ok(json!({"type": "send_message", "session_id": "s1", "from": "owner", "text": "ask Bash"}));
    asked.recv_timeout(WAIT).unwrap();
    rig.ok(json!({"type": "end", "session_id": "s1"}));
    release.send(GateOutcome::Answer { allow: true, by: "late".into(), audit_unavailable: None }).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(300));
    let log = rig.log("s1");
    assert_eq!(count(&log, "approval_decided"), 0);
    assert_eq!(count(&log, "session_ended"), 1);
}

#[test]
fn without_a_gate_the_supervisor_asks_the_owner_as_it_did_before() {
    let rig = Rig::with(ClaudeOptions { program: fake_claude(), approvals: Approvals::AskHost, ..ClaudeOptions::default() });
    rig.start("s1");
    rig.ok(json!({"type": "send_message", "session_id": "s1", "from": "owner", "text": "ask Bash"}));
    rig.wait_log("s1", "the request", WAIT, |l| count(l, "approval_requested") == 1);
    std::thread::sleep(std::time::Duration::from_millis(200));
    assert_eq!(rig.state("s1"), Some(SessionState::WaitingApproval));
    let (code, _) = rig.refused(json!({"type": "allow_always", "session_id": "s1", "request_id": "fake-req-1", "scope": "user"}));
    assert_eq!(code, RejectCode::WrongState, "there is nowhere to keep a rule");
}

#[test]
fn the_audit_log_s_first_write_is_the_gate_s_and_an_existing_log_is_added_to() {
    let world = World::new(None);
    append(
        &world.audit_file(),
        NewEntry { at: "2026-12-04T09:00:00Z".into(), who: "owner".into(), what: "policy.change".into(), scope: "user".into(), decision: None, detail: Some("before".into()) },
    )
    .unwrap();
    world.rig.start("s1");
    world.ask("s1", "Edit");
    world.turn_ended("s1", 1);
    let records = world.audit();
    assert_eq!(records.len(), 2);
    assert_eq!(records[0].detail.as_deref(), Some("before"));
    assert_eq!(records[1].what, "approval.request");
}

// ---- one answer for one request (found by reading Orca's claim() in 2026-12-11; ADR 0019 consequences) --------------------

/// A gate that leaves every request to the owner and holds the first answer it is asked to record until the test lets it go, so
/// that a second answer can arrive while the first is being recorded. It counts what it was asked to do.
struct OneAtATime {
    answers_recorded: AtomicUsize,
    rules_kept: AtomicUsize,
    first_is_in: Sender<()>,
    let_it_go: Mutex<Receiver<()>>,
}

impl ApprovalGate for OneAtATime {
    fn on_request(&self, _: &ApprovalRequest) -> GateOutcome {
        GateOutcome::AskOwner
    }

    fn record_owner_answer(&self, _: &ApprovalRequest, _: bool) -> Result<(), String> {
        if self.answers_recorded.fetch_add(1, Ordering::SeqCst) == 0 {
            self.first_is_in.send(()).unwrap();
            self.let_it_go.lock().unwrap().recv_timeout(WAIT).expect("the test let the first answer go");
        }
        Ok(())
    }

    fn allow_always(&self, _: &ApprovalRequest, _: AlwaysScope) -> Result<(), String> {
        self.rules_kept.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

/// A request that is waiting, and a first answer (an allow) that has reached the gate and is being recorded.
fn first_answer_in_the_gate() -> (Rig, Arc<OneAtATime>, Sender<()>, Receiver<Response>) {
    let (first_is_in, in_the_gate) = channel();
    let (release, let_it_go) = channel();
    let gate = Arc::new(OneAtATime { answers_recorded: AtomicUsize::new(0), rules_kept: AtomicUsize::new(0), first_is_in, let_it_go: Mutex::new(let_it_go) });
    let options = ClaudeOptions { program: fake_claude(), approvals: Approvals::AskHost, ..ClaudeOptions::default() };
    let rig = Rig::with_gate(options, gate.clone());
    rig.start("s1");
    rig.ok(json!({"type": "send_message", "session_id": "s1", "from": "owner", "text": "ask Bash"}));
    rig.wait_log("s1", "the request", WAIT, |l| count(l, "approval_requested") == 1);
    let supervisor = rig.sup.clone();
    let request = json!({"v": 1, "id": 9001, "command": {"type": "answer_approval", "session_id": "s1", "request_id": "fake-req-1", "allow": true}}).to_string();
    let first = in_thread(move || serde_json::from_str::<Response>(&supervisor.handle_json(&request)).unwrap());
    in_the_gate.recv_timeout(WAIT).expect("the first answer reached the gate");
    (rig, gate, release, first)
}

#[test]
fn a_second_answer_to_a_request_whose_first_answer_is_being_recorded_is_refused_and_not_recorded() {
    let (rig, gate, release, first) = first_answer_in_the_gate();
    let second = rig.call(json!({"type": "answer_approval", "session_id": "s1", "request_id": "fake-req-1", "allow": false}));
    let recorded = gate.answers_recorded.load(Ordering::SeqCst);
    release.send(()).unwrap();
    let first = within(&first, WAIT, "the first answer's reply");
    assert_eq!(recorded, 1, "the gate was asked to record two answers to one request: second reply {:?}", second.outcome);
    assert!(matches!(second.outcome, Outcome::Rejected { code: RejectCode::WrongState, .. }), "the second answer was not refused: {:?}", second.outcome);
    assert!(matches!(first.outcome, Outcome::Ok { .. }), "the first answer was not delivered: {:?}", first.outcome);
    let log = rig.wait_log("s1", "the turn to end", WAIT, |l| count(l, "turn_ended") == 1);
    assert_eq!(count(&log, "approval_answered"), 1);
    assert_eq!(words(&log), "ran Bash input=echo hi", "the first answer (the allow) is the one that counted");
    assert_eq!(gate.answers_recorded.load(Ordering::SeqCst), 1);
}

#[test]
fn an_allow_always_for_a_request_whose_answer_is_being_recorded_is_refused_and_keeps_no_rule() {
    let (rig, gate, release, first) = first_answer_in_the_gate();
    let second = rig.call(json!({"type": "allow_always", "session_id": "s1", "request_id": "fake-req-1", "scope": "user"}));
    let kept = gate.rules_kept.load(Ordering::SeqCst);
    release.send(()).unwrap();
    within(&first, WAIT, "the first answer's reply");
    assert_eq!(kept, 0, "a rule was kept for a request that was already being answered: second reply {:?}", second.outcome);
    assert!(matches!(second.outcome, Outcome::Rejected { code: RejectCode::WrongState, .. }), "the allow always was not refused: {:?}", second.outcome);
}

// ---- an owner's allow is decided again when it arrives (ADR 0019, decision 11) ---------------------------------------------

fn deny_rule(id: &str, target: Target) -> Rule {
    Rule { id: id.into(), target, decision: Decision::Deny, scope: Scope::User, set_at: "2026-12-11T10:00:00Z".into(), set_by: "owner".into() }
}

/// A Builder world with a request for `tool` that the profile asks about and that is waiting for the owner.
fn waiting_for(tool: &str) -> World {
    let world = World::new(Some(ProfileName::Builder));
    world.rig.start("s1");
    world.ask("s1", tool);
    world.rig.wait_log("s1", "the request", WAIT, |l| count(l, "approval_requested") == 1);
    wait_until("the ask to be recorded", WAIT, || world.audit().len() == 1);
    assert_eq!(world.rig.state("s1"), Some(SessionState::WaitingApproval));
    world
}

fn answer(allow: bool) -> serde_json::Value {
    json!({"type": "answer_approval", "session_id": "s1", "request_id": "fake-req-1", "allow": allow})
}

#[test]
fn an_owners_allow_is_refused_when_a_deny_rule_now_applies_and_the_approval_keeps_waiting_for_the_owners_deny() {
    let world = waiting_for("Bash");
    // the owner's rules change while the approval waits
    save(&world.rules_file(), &Rules { profile: ProfileName::Builder, rules: vec![deny_rule("deny-bash", Target::Tool("Bash".into()))], ..Rules::default() }).unwrap();
    let (code, message) = world.rig.refused(answer(true));
    assert_eq!(code, RejectCode::WrongState);
    assert!(message.contains("the gate now denies this request") && message.contains("rule deny-bash") && message.contains("keeps waiting"), "{message}");
    assert_eq!(world.rig.state("s1"), Some(SessionState::WaitingApproval));
    assert_eq!(count(&world.rig.log("s1"), "approval_answered"), 0, "nothing was delivered");
    // the refusal is in the audit log as a decision of the gate, with the reason, and the owner's allow is not recorded as given
    let records = world.audit();
    let refused: Vec<&AuditRecord> = records.iter().filter(|r| r.what == "approval.answer.refused").collect();
    assert_eq!(refused.len(), 1);
    assert_eq!((refused[0].who.as_str(), refused[0].decision.as_deref(), refused[0].scope.as_str()), ("gate", Some("deny"), "session:s1"));
    assert!(refused[0].detail.as_deref().unwrap().contains("deny-bash"), "{:?}", refused[0].detail);
    assert!(records.iter().all(|r| r.what != "approval.answer"));
    // the owner's deny is delivered, without the check, and ends it
    world.rig.ok(answer(false));
    let log = world.turn_ended("s1", 1);
    assert_eq!(words(&log), "refused Bash: The owner did not allow this.");
    assert!(world.audit().iter().any(|r| r.what == "approval.answer" && r.decision.as_deref() == Some("deny")));
}

#[test]
fn an_allow_always_is_refused_when_a_deny_rule_now_applies_and_keeps_no_rule() {
    let world = waiting_for("Bash");
    let deny = Rules { profile: ProfileName::Builder, rules: vec![deny_rule("deny-net", Target::Capability(Capability::RunCommands))], ..Rules::default() };
    save(&world.rules_file(), &deny).unwrap();
    let (code, message) = world.rig.refused(json!({"type": "allow_always", "session_id": "s1", "request_id": "fake-req-1", "scope": "project"}));
    assert_eq!(code, RejectCode::WrongState);
    assert!(message.contains("the gate now denies this request") && message.contains("no rule was kept"), "{message}");
    let Loaded::Ok(after) = load(&world.rules_file()) else { panic!("the file is not usable") };
    assert_eq!(after, deny, "the file is as the owner left it: no rule was added");
    assert!(world.audit().iter().all(|r| r.what != "policy.change" && r.what != "approval.answer"));
    assert_eq!(world.rig.state("s1"), Some(SessionState::WaitingApproval));
    // the claim was given back: the owner's deny still works
    world.rig.ok(answer(false));
}

#[test]
fn an_owners_allow_is_refused_when_the_profile_now_denies_the_tool_or_the_file_cannot_be_read_and_is_delivered_when_nothing_denies() {
    use dream_command_lib::gate::policy::ProfileSpec;
    // the profile in use now denies what it asked about
    let world = World::new(None);
    let asking = ProfileSpec { capabilities: [(Capability::EditFiles, Decision::Ask)].into_iter().collect(), unknown_tools: Decision::Ask };
    save(&world.rules_file(), &Rules { profile: ProfileName::Custom, custom: asking, ..Rules::default() }).unwrap();
    world.rig.start("s1");
    world.ask("s1", "Edit");
    world.rig.wait_log("s1", "the request", WAIT, |l| count(l, "approval_requested") == 1);
    wait_until("the ask to be recorded", WAIT, || world.audit().len() == 1);
    let denying = ProfileSpec { capabilities: [(Capability::EditFiles, Decision::Deny)].into_iter().collect(), unknown_tools: Decision::Ask };
    save(&world.rules_file(), &Rules { profile: ProfileName::Custom, custom: denying, ..Rules::default() }).unwrap();
    let (_, message) = world.rig.refused(answer(true));
    assert!(message.contains("profile custom sets edit_files"), "{message}");
    // the file cannot be read now: everything is denied, the owner's allow too
    std::fs::write(world.rules_file(), "{ not json").unwrap();
    let (_, message) = world.rig.refused(answer(true));
    assert!(message.contains("rules file is unusable"), "{message}");
    // mended, with nothing that denies: the same allow is delivered
    save(&world.rules_file(), &Rules { profile: ProfileName::Builder, ..Rules::default() }).unwrap();
    world.rig.ok(answer(true));
    let log = world.turn_ended("s1", 1);
    assert_eq!(words(&log), "ran Edit input=echo hi");
}

#[test]
fn a_refusal_whose_record_cannot_be_written_is_still_a_refusal() {
    let world = waiting_for("Bash");
    save(&world.rules_file(), &Rules { profile: ProfileName::Builder, rules: vec![deny_rule("deny-bash", Target::Tool("Bash".into()))], ..Rules::default() }).unwrap();
    break_the_audit_log(&world);
    let (code, message) = world.rig.refused(answer(true));
    assert_eq!(code, RejectCode::WrongState);
    assert!(message.contains("the gate now denies this request"), "{message}");
    assert_eq!(world.rig.state("s1"), Some(SessionState::WaitingApproval));
    assert_eq!(count(&world.rig.log("s1"), "approval_answered"), 0);
}

fn project_deny(world: &World) -> Rule {
    Rule { id: "deny-here".into(), target: Target::Tool("Bash".into()), decision: Decision::Deny, scope: Scope::Project(world.rig.work_text()), set_at: "2026-12-11T10:00:00Z".into(), set_by: "owner".into() }
}

#[test]
fn an_owners_allow_is_refused_for_a_deny_rule_of_the_sessions_folder_and_not_for_one_of_another_folder() {
    // a deny rule for this folder: refused
    let world = waiting_for("Bash");
    save(&world.rules_file(), &Rules { profile: ProfileName::Builder, rules: vec![project_deny(&world)], ..Rules::default() }).unwrap();
    let (_, message) = world.rig.refused(answer(true));
    assert!(message.contains("rule deny-here") && message.contains(&format!("project:{}", world.rig.work_text())), "{message}");
    // a deny rule for another folder does not touch this request: the owner's allow is delivered
    let world = waiting_for("Bash");
    let elsewhere = Rule { scope: Scope::Project("C:/some/other/folder".into()), ..project_deny(&world) };
    save(&world.rules_file(), &Rules { profile: ProfileName::Builder, rules: vec![elsewhere], ..Rules::default() }).unwrap();
    world.rig.ok(answer(true));
    assert_eq!(words(&world.turn_ended("s1", 1)), "ran Bash input=echo hi");
}

#[test]
fn an_owners_deny_is_in_the_sessions_log_as_a_deny() {
    let world = waiting_for("Bash");
    world.rig.ok(answer(false));
    let log = world.turn_ended("s1", 1);
    let answered: Vec<bool> = log.iter().filter_map(|e| if let EventKind::ApprovalAnswered { allow, .. } = &e.kind { Some(*allow) } else { None }).collect();
    assert_eq!(answered, [false], "one answer, and it denies");
}
