// What the Gate page may show and change. The page reads the rules as they are, says why a request is asked, and can take an
// ALLOW rule away; it can never take a deny or an ask rule away, because that would loosen the gate (ADR 0019, 0027).
// What hurts if this is wrong: a script in the window removing a deny rule, a removal that is not recorded, an unusable rules
// file shown as if it were fine, and an explanation that says more than the gate decided.

mod support;

use dream_command_lib::commands::audit_log::{log_path, read_log};
use dream_command_lib::gate::policy::{Decision, ProfileName, Rule, Scope, Target};
use dream_command_lib::gate::store::{load, rules_path, save, Loaded, Rules};
use dream_command_lib::gate::Gate;
use dream_command_lib::supervisor::approval::{ApprovalGate, ApprovalRequest};
use dream_command_lib::supervisor::protocol::AlwaysScope;
use support::Dir;

fn bash() -> ApprovalRequest {
    ApprovalRequest { session_id: "s1".into(), cwd: "C:/work/app".into(), request_id: "r1".into(), tool: "Bash".into(), argument: Some("npm test".into()) }
}

fn rule(id: &str, decision: Decision) -> Rule {
    Rule { id: id.into(), target: Target::Tool("Bash".into()), decision, scope: Scope::User, set_at: "2026-12-26T00:00:00Z".into(), set_by: "owner".into() }
}

#[test]
fn the_explanation_names_the_profile_and_the_capability_and_not_the_command() {
    let app = Dir::new();
    let gate = Gate::new(app.path());
    let why = gate.explain(&bash()).expect("the gate explains");
    assert!(why.contains("reviewer") && why.contains("run_commands"), "{why}");
    assert!(!why.contains("npm test"), "the command is not part of the explanation: {why}");
}

#[test]
fn an_allow_rule_can_be_taken_away_and_the_removal_is_recorded() {
    let app = Dir::new();
    let gate = Gate::new(app.path());
    gate.allow_always(&bash(), AlwaysScope::User).unwrap();
    let id = match load(&rules_path(app.path())) {
        Loaded::Ok(rules) => rules.rules[0].id.clone(),
        other => panic!("{other:?}"),
    };
    let shown = gate.overview().unwrap().to_string();
    assert!(shown.contains(&id), "the page lists the rule: {shown}");

    gate.remove_allow_rule(&id).unwrap();

    assert!(matches!(load(&rules_path(app.path())), Loaded::Ok(rules) if rules.rules.is_empty()));
    let log = read_log(&log_path(app.path()), None).unwrap();
    assert!(log.records.iter().any(|r| r.record.what == "policy.change" && r.record.detail.as_deref().unwrap_or("").contains("remove allow rule")), "the removal is in the audit log");
}

#[test]
fn a_deny_rule_or_an_ask_rule_cannot_be_removed_from_the_page() {
    let app = Dir::new();
    save(&rules_path(app.path()), &Rules { profile: ProfileName::Builder, rules: vec![rule("deny-1", Decision::Deny), rule("ask-1", Decision::Ask)], ..Rules::default() }).unwrap();
    let gate = Gate::new(app.path());
    assert!(gate.remove_allow_rule("deny-1").is_err());
    assert!(gate.remove_allow_rule("ask-1").is_err());
    assert!(gate.remove_allow_rule("no-such-rule").is_err());
    assert!(matches!(load(&rules_path(app.path())), Loaded::Ok(rules) if rules.rules.len() == 2), "both rules are still there");
    assert_eq!(gate.verdict(&bash()).decision, Decision::Deny, "and the deny still decides");
}

#[test]
fn an_unusable_rules_file_is_shown_as_a_problem() {
    let app = Dir::new();
    std::fs::create_dir_all(rules_path(app.path()).parent().unwrap()).unwrap();
    std::fs::write(rules_path(app.path()), "{ not json").unwrap();
    let shown = Gate::new(app.path()).overview().unwrap();
    assert!(shown["rules_problem"].as_str().unwrap_or("").contains("not valid"), "{shown}");
}
