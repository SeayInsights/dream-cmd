// Tests of the approval gate's decision and of its rules file (work order 8aba9518; ADR 0007, 0011 and 0019). The decision is
// pure, so every answer is asked of it directly; the file is real, in a temporary directory.
use std::path::PathBuf;

use dream_command_lib::gate::policy::{
    builder, capability_of, custom_default, decide, research, reviewer, Capability, Decision, ProfileName, ProfileSpec, Request, Rule, Scope, Target, Why, CAPABILITIES,
};
use dream_command_lib::gate::store::{load, rules_path, save, Loaded, Rules, MAX_RULES_BYTES, RULES_VERSION};

fn ask<'a>(tool: &'a str) -> Request<'a> {
    Request { session_id: "s1", cwd: "C:/work/app", tool, first_use: false }
}

fn rule(id: &str, target: Target, decision: Decision, scope: Scope) -> Rule {
    Rule { id: id.into(), target, decision, scope, set_at: "2026-12-04T10:00:00Z".into(), set_by: "owner".into() }
}

fn tool(name: &str) -> Target {
    Target::Tool(name.into())
}

fn verdict(profile: ProfileName, spec: &ProfileSpec, rules: &[Rule], tool: &str) -> (Decision, Why) {
    let v = decide(profile, spec, rules, &ask(tool));
    (v.decision, v.why)
}

// ---- tools and capabilities ------------------------------------------------------------------------------------------

#[test]
fn a_tool_is_placed_by_its_exact_name_and_a_near_name_is_not_known() {
    for (name, capability) in [
        ("Read", Capability::ReadFiles),
        ("Grep", Capability::ReadFiles),
        ("Edit", Capability::EditFiles),
        ("Write", Capability::EditFiles),
        ("Bash", Capability::RunCommands),
        ("WebFetch", Capability::Network),
        ("mcp__dream-studio__get_project_state", Capability::DreamStudio),
        ("Glob", Capability::ReadFiles),
        ("LS", Capability::ReadFiles),
        ("NotebookRead", Capability::ReadFiles),
        ("MultiEdit", Capability::EditFiles),
        ("NotebookEdit", Capability::EditFiles),
        ("BashOutput", Capability::RunCommands),
        ("KillShell", Capability::RunCommands),
        ("PowerShell", Capability::RunCommands),
        ("WebSearch", Capability::Network),
        ("Task", Capability::AgentTools),
        ("Agent", Capability::AgentTools),
        ("Skill", Capability::AgentTools),
        ("ToolSearch", Capability::AgentTools),
        ("TodoWrite", Capability::AgentTools),
        ("TaskStop", Capability::AgentTools),
        ("mcp__dream_studio__anything", Capability::DreamStudio),
    ] {
        assert_eq!(capability_of(name), Some(capability), "{name}");
    }
    for name in ["bash", "BASH", "Bash ", "ReadX", "Rea", "mcp__other__thing", "", "task", "Powershell", "powershell", "TaskX", "Skills"] {
        assert_eq!(capability_of(name), None, "{name:?}");
    }
}

#[test]
fn a_tool_of_dream_studio_is_one_whose_name_begins_with_the_whole_prefix() {
    for name in ["mcp__dream-studio-evil__x", "mcp__dream-studio", "mcp__dream_studio", "mcp__dream_studio-evil__x", "mcp__dream_studio_evil__x", "mcp__dream-studios__x", "mcp__Dream-Studio__x"] {
        assert_eq!(capability_of(name), None, "{name:?} is not a tool of Dream Studio");
    }
    assert_eq!(capability_of("mcp__dream-studio__"), Some(Capability::DreamStudio));
    assert_eq!(capability_of("mcp__dream_studio__get"), Some(Capability::DreamStudio));
}

#[test]
fn every_capability_has_a_name_and_every_built_in_profile_says_something_about_each() {
    for profile in [reviewer(), builder(), custom_default()] {
        for capability in CAPABILITIES {
            assert!(profile.capabilities.contains_key(&capability), "{capability:?}");
        }
    }
    let words: Vec<&str> = CAPABILITIES.iter().map(|c| c.word()).collect();
    assert_eq!(words, ["read_files", "edit_files", "run_commands", "network", "git_commit", "git_push", "dream_studio", "agent_tools", "handoffs", "connections"]);
}

// ---- the profile is the envelope ----------------------------------------------------------------------------------

#[test]
fn each_built_in_profile_is_exactly_what_adr_0019_says() {
    use Capability::*;
    use Decision::*;
    let table = |entries: [(Capability, Decision); 10]| entries.into_iter().collect::<std::collections::BTreeMap<_, _>>();
    let r = reviewer();
    assert_eq!(r.capabilities, table([(ReadFiles, Allow), (EditFiles, Deny), (RunCommands, Ask), (Network, Deny), (GitCommit, Deny), (GitPush, Deny), (DreamStudio, Ask), (AgentTools, Allow), (Handoffs, Allow), (Connections, Deny)]));
    assert_eq!(r.unknown_tools, Deny);
    let b = builder();
    assert_eq!(b.capabilities, table([(ReadFiles, Allow), (EditFiles, Allow), (RunCommands, Ask), (Network, Ask), (GitCommit, Ask), (GitPush, Deny), (DreamStudio, Ask), (AgentTools, Allow), (Handoffs, Allow), (Connections, Ask)]));
    assert_eq!(b.unknown_tools, Ask);
    let c = custom_default();
    assert_eq!(c.capabilities, table([(ReadFiles, Ask), (EditFiles, Ask), (RunCommands, Ask), (Network, Ask), (GitCommit, Ask), (GitPush, Ask), (DreamStudio, Ask), (AgentTools, Ask), (Handoffs, Ask), (Connections, Ask)]));
    assert_eq!(c.unknown_tools, Ask);
}

#[test]
fn the_reviewer_reads_and_is_asked_for_commands_and_denied_the_rest() {
    let spec = reviewer();
    let name = ProfileName::Reviewer;
    assert_eq!(verdict(name, &spec, &[], "Read").0, Decision::Allow);
    assert_eq!(verdict(name, &spec, &[], "Edit").0, Decision::Deny);
    assert_eq!(verdict(name, &spec, &[], "WebFetch").0, Decision::Deny);
    assert_eq!(verdict(name, &spec, &[], "Bash").0, Decision::Ask);
    assert_eq!(verdict(name, &spec, &[], "SomeNewTool").0, Decision::Deny, "a tool it does not know is denied");
    let (_, why) = verdict(name, &spec, &[], "Edit");
    assert_eq!(why, Why::Profile { profile: ProfileName::Reviewer, capability: Some(Capability::EditFiles) });
    assert_eq!(why.text(), "profile reviewer sets edit_files");
}

#[test]
fn the_builder_edits_and_is_asked_for_the_rest_and_a_tool_it_does_not_know_is_asked() {
    let spec = builder();
    let name = ProfileName::Builder;
    assert_eq!(verdict(name, &spec, &[], "Edit").0, Decision::Allow);
    assert_eq!(verdict(name, &spec, &[], "Read").0, Decision::Allow);
    assert_eq!(verdict(name, &spec, &[], "WebFetch").0, Decision::Ask);
    assert_eq!(verdict(name, &spec, &[], "Bash").0, Decision::Ask);
    assert_eq!(verdict(name, &spec, &[], "SomeNewTool").0, Decision::Ask);
    assert_eq!(verdict(name, &spec, &[], "SomeNewTool").1.text(), "profile builder sets tools it does not know");
}

#[test]
fn a_capability_a_profile_does_not_list_is_denied() {
    let spec = ProfileSpec { capabilities: [(Capability::ReadFiles, Decision::Allow)].into_iter().collect(), unknown_tools: Decision::Allow };
    assert_eq!(verdict(ProfileName::Custom, &spec, &[], "Read").0, Decision::Allow);
    assert_eq!(verdict(ProfileName::Custom, &spec, &[], "Edit").0, Decision::Deny);
}

#[test]
fn a_command_is_held_to_ask_unless_both_git_capabilities_are_allowed() {
    let mut spec = builder();
    spec.capabilities.insert(Capability::RunCommands, Decision::Allow);
    // git commit asks and git push is denied: a command could be either, so it asks
    let (decision, why) = verdict(ProfileName::Builder, &spec, &[], "Bash");
    assert_eq!((decision, why), (Decision::Ask, Why::GitHeld));
    spec.capabilities.insert(Capability::GitCommit, Decision::Allow);
    assert_eq!(verdict(ProfileName::Builder, &spec, &[], "Bash").0, Decision::Ask, "a push is still denied");
    spec.capabilities.insert(Capability::GitPush, Decision::Allow);
    assert_eq!(verdict(ProfileName::Builder, &spec, &[], "Bash").0, Decision::Allow);
    // a denied command stays denied, and is not softened to a question
    spec.capabilities.insert(Capability::RunCommands, Decision::Deny);
    spec.capabilities.insert(Capability::GitPush, Decision::Deny);
    assert_eq!(verdict(ProfileName::Builder, &spec, &[], "Bash").0, Decision::Deny);
}

// ---- rules ----------------------------------------------------------------------------------------------------------

#[test]
fn a_deny_rule_beats_the_profile_and_every_allow_rule() {
    let rules = vec![
        rule("allow-all", Target::Capability(Capability::EditFiles), Decision::Allow, Scope::User),
        rule("deny-edit", tool("Edit"), Decision::Deny, Scope::User),
    ];
    let (decision, why) = verdict(ProfileName::Builder, &builder(), &rules, "Edit");
    assert_eq!(decision, Decision::Deny);
    assert_eq!(why, Why::Rule { id: "deny-edit".into(), scope: "user".into() });
    // the order of the rules does not matter
    let reversed: Vec<Rule> = rules.into_iter().rev().collect();
    assert_eq!(verdict(ProfileName::Builder, &builder(), &reversed, "Edit").0, Decision::Deny);
    // a tool the rule is not about is not touched
    assert_eq!(verdict(ProfileName::Builder, &builder(), &reversed, "Write").0, Decision::Allow);
}

#[test]
fn a_deny_rule_for_a_capability_denies_every_tool_of_it() {
    let rules = vec![rule("no-net", Target::Capability(Capability::Network), Decision::Deny, Scope::User)];
    assert_eq!(verdict(ProfileName::Builder, &builder(), &rules, "WebFetch").0, Decision::Deny);
    assert_eq!(verdict(ProfileName::Builder, &builder(), &rules, "WebSearch").0, Decision::Deny);
    assert_eq!(verdict(ProfileName::Builder, &builder(), &rules, "Edit").0, Decision::Allow);
}

#[test]
fn allow_always_turns_an_ask_into_an_allow_and_nothing_more() {
    let rules = vec![rule("bash-ok", tool("Bash"), Decision::Allow, Scope::User)];
    let (decision, why) = verdict(ProfileName::Builder, &builder(), &rules, "Bash");
    assert_eq!((decision, why), (Decision::Allow, Why::Rule { id: "bash-ok".into(), scope: "user".into() }));
    // it does not open what the profile denies
    let rules = vec![rule("edit-ok", tool("Edit"), Decision::Allow, Scope::User), rule("net-ok", Target::Capability(Capability::Network), Decision::Allow, Scope::User)];
    assert_eq!(verdict(ProfileName::Reviewer, &reviewer(), &rules, "Edit").0, Decision::Deny);
    assert_eq!(verdict(ProfileName::Reviewer, &reviewer(), &rules, "WebFetch").0, Decision::Deny);
    // nor a tool the reviewer does not know
    let rules = vec![rule("new-ok", tool("SomeNewTool"), Decision::Allow, Scope::User)];
    assert_eq!(verdict(ProfileName::Reviewer, &reviewer(), &rules, "SomeNewTool").0, Decision::Deny);
    assert_eq!(verdict(ProfileName::Builder, &builder(), &rules, "SomeNewTool").0, Decision::Allow);
}

#[test]
fn an_ask_rule_turns_an_allow_into_an_ask_and_changes_nothing_else() {
    let rules = vec![rule("ask-edit", tool("Edit"), Decision::Ask, Scope::User)];
    assert_eq!(verdict(ProfileName::Builder, &builder(), &rules, "Edit").0, Decision::Ask);
    assert_eq!(verdict(ProfileName::Reviewer, &reviewer(), &rules, "Edit").0, Decision::Deny, "a deny is not softened");
}

#[test]
fn a_command_is_held_when_either_git_capability_is_not_allowed_whichever_one_it_is() {
    let mut spec = builder();
    spec.capabilities.insert(Capability::RunCommands, Decision::Allow);
    // a push is open and a commit is asked: a command could be a commit
    spec.capabilities.insert(Capability::GitPush, Decision::Allow);
    spec.capabilities.insert(Capability::GitCommit, Decision::Ask);
    assert_eq!(verdict(ProfileName::Builder, &spec, &[], "Bash"), (Decision::Ask, Why::GitHeld));
    spec.capabilities.insert(Capability::GitCommit, Decision::Deny);
    assert_eq!(verdict(ProfileName::Builder, &spec, &[], "Bash"), (Decision::Ask, Why::GitHeld));
    // a commit is open and a push is asked
    spec.capabilities.insert(Capability::GitCommit, Decision::Allow);
    spec.capabilities.insert(Capability::GitPush, Decision::Ask);
    assert_eq!(verdict(ProfileName::Builder, &spec, &[], "Bash"), (Decision::Ask, Why::GitHeld));
    // a capability the profile does not list is a deny, which holds the command too
    spec.capabilities.remove(&Capability::GitPush);
    assert_eq!(verdict(ProfileName::Builder, &spec, &[], "Bash"), (Decision::Ask, Why::GitHeld));
    spec.capabilities.insert(Capability::GitPush, Decision::Allow);
    assert_eq!(verdict(ProfileName::Builder, &spec, &[], "Bash").0, Decision::Allow);
}

#[test]
fn a_rule_for_a_session_is_for_that_session_and_not_for_one_whose_name_begins_with_it() {
    let rules = vec![rule("one", tool("Bash"), Decision::Allow, Scope::Session("s1".into()))];
    for (session, applies) in [("s1", true), ("s10", false), ("s11", false), ("s", false), ("S1", false), ("xs1", false)] {
        let request = Request { session_id: session, cwd: "C:/work/app", tool: "Bash", first_use: false };
        let v = decide(ProfileName::Builder, &builder(), &rules, &request);
        assert_eq!(v.decision == Decision::Allow, applies, "session {session}");
    }
}

#[test]
fn an_allow_rule_opens_a_command_that_is_held_for_git_because_that_is_an_ask_and_the_owner_chose_it() {
    let mut spec = builder();
    spec.capabilities.insert(Capability::RunCommands, Decision::Allow);
    // held to an ask because a push is denied
    assert_eq!(verdict(ProfileName::Builder, &spec, &[], "Bash").1, Why::GitHeld);
    let rules = vec![rule("bash-ok", tool("Bash"), Decision::Allow, Scope::User)];
    let (decision, why) = verdict(ProfileName::Builder, &spec, &rules, "Bash");
    assert_eq!((decision, why), (Decision::Allow, Why::Rule { id: "bash-ok".into(), scope: "user".into() }));
    // a rule that asks leaves it asked, and one that denies denies it
    let asks = vec![rule("bash-ask", tool("Bash"), Decision::Ask, Scope::User)];
    assert_eq!(verdict(ProfileName::Builder, &spec, &asks, "Bash").0, Decision::Ask);
    let denies = vec![rule("bash-no", tool("Bash"), Decision::Deny, Scope::User)];
    assert_eq!(verdict(ProfileName::Builder, &spec, &denies, "Bash").0, Decision::Deny);
}

#[test]
fn a_rule_for_a_capability_is_not_about_a_tool_the_gate_does_not_know() {
    let allow_net = vec![rule("net", Target::Capability(Capability::Network), Decision::Allow, Scope::User)];
    assert_eq!(verdict(ProfileName::Builder, &builder(), &allow_net, "WebFetch").0, Decision::Allow);
    assert_eq!(verdict(ProfileName::Builder, &builder(), &allow_net, "SomeNewTool").0, Decision::Ask, "an allow for the network is not an allow for a tool nobody placed");
    let deny_net = vec![rule("net", Target::Capability(Capability::Network), Decision::Deny, Scope::User)];
    assert_eq!(verdict(ProfileName::Builder, &builder(), &deny_net, "SomeNewTool").0, Decision::Ask, "nor a deny");
    assert_eq!(verdict(ProfileName::Builder, &builder(), &deny_net, "WebFetch").0, Decision::Deny);
}

#[test]
fn a_rule_for_a_tool_is_matched_by_the_whole_name() {
    let rules = vec![rule("web", tool("Web"), Decision::Allow, Scope::User), rule("bas", tool("Ba"), Decision::Allow, Scope::User)];
    assert_eq!(verdict(ProfileName::Builder, &builder(), &rules, "WebFetch").0, Decision::Ask, "a tool whose name begins with the rule's is not the rule's tool");
    assert_eq!(verdict(ProfileName::Builder, &builder(), &rules, "Bash").0, Decision::Ask);
    let exact = vec![rule("web", tool("WebFetch"), Decision::Allow, Scope::User)];
    assert_eq!(verdict(ProfileName::Builder, &builder(), &exact, "WebFetch").0, Decision::Allow);
    assert_eq!(verdict(ProfileName::Builder, &builder(), &exact, "WebFetchMore").0, Decision::Ask);
    assert_eq!(verdict(ProfileName::Builder, &builder(), &exact, "webfetch").0, Decision::Ask, "case matters");
}

#[test]
fn every_kind_of_rule_applies_in_every_scope_and_for_a_tool_and_for_a_capability_and_only_there() {
    let inside = Request { session_id: "s1", cwd: "C:/work/app", tool: "Edit", first_use: false };
    let other_session = Request { session_id: "s2", cwd: "C:/work/app", tool: "Edit", first_use: false };
    let other_folder = Request { session_id: "s1", cwd: "C:/elsewhere", tool: "Edit", first_use: false };
    let scopes = [("user", Scope::User), ("project", Scope::Project("C:/work/app".into())), ("session", Scope::Session("s1".into()))];
    let targets = [("tool", tool("Edit")), ("capability", Target::Capability(Capability::EditFiles))];
    // the Builder allows Edit, so a rule that asks or denies is seen; a rule that allows is seen on Bash, which the Builder asks about
    for (decision, expected_inside, expected_outside) in [(Decision::Deny, Decision::Deny, Decision::Allow), (Decision::Ask, Decision::Ask, Decision::Allow)] {
        for (scope_name, scope) in &scopes {
            for (target_name, target) in &targets {
                let rules = vec![rule("r", target.clone(), decision, scope.clone())];
                let got = decide(ProfileName::Builder, &builder(), &rules, &inside).decision;
                assert_eq!(got, expected_inside, "{decision:?} rule for a {target_name} in the {scope_name} scope");
                if *scope_name == "project" {
                    assert_eq!(decide(ProfileName::Builder, &builder(), &rules, &other_folder).decision, expected_outside, "another folder, {decision:?} {target_name}");
                    assert_eq!(decide(ProfileName::Builder, &builder(), &rules, &other_session).decision, expected_inside, "another session in the folder, {decision:?} {target_name}");
                }
                if *scope_name == "session" {
                    assert_eq!(decide(ProfileName::Builder, &builder(), &rules, &other_session).decision, expected_outside, "another session, {decision:?} {target_name}");
                    assert_eq!(decide(ProfileName::Builder, &builder(), &rules, &other_folder).decision, expected_inside, "the session in another folder, {decision:?} {target_name}");
                }
                if *scope_name == "user" {
                    assert_eq!(decide(ProfileName::Builder, &builder(), &rules, &other_folder).decision, expected_inside);
                    assert_eq!(decide(ProfileName::Builder, &builder(), &rules, &other_session).decision, expected_inside);
                }
            }
        }
    }
    // a rule that allows loosens an ask in the same scopes, for a tool and for a capability
    let bash = Request { session_id: "s1", cwd: "C:/work/app", tool: "Bash", first_use: false };
    for (scope_name, scope) in &scopes {
        for (target_name, target) in [("tool", tool("Bash")), ("capability", Target::Capability(Capability::RunCommands))] {
            let rules = vec![rule("r", target, Decision::Allow, scope.clone())];
            assert_eq!(decide(ProfileName::Builder, &builder(), &rules, &bash).decision, Decision::Allow, "allow rule for a {target_name} in the {scope_name} scope");
        }
    }
}

#[test]
fn a_rule_applies_only_in_its_scope() {
    let in_session = rule("one", tool("Bash"), Decision::Allow, Scope::Session("s1".into()));
    let in_project = rule("two", tool("Bash"), Decision::Allow, Scope::Project("C:/work/app".into()));
    for (rule, tool_name, other_session, other_cwd, applies) in [
        (&in_session, "Bash", "s1", "C:/elsewhere", true),
        (&in_session, "Bash", "s2", "C:/work/app", false),
        (&in_project, "Bash", "s9", "C:/work/app", true),
        (&in_project, "Bash", "s1", "C:/work/app2", false),
        (&in_project, "Bash", "s1", "C:/work", false),
        (&in_project, "Bash", "s1", "c:/work/app", false), // a folder is matched exactly; the session's folder is made canonical by the supervisor's caller
        (&in_session, "WebFetch", "s1", "C:/work/app", false),
    ] {
        let request = Request { session_id: other_session, cwd: other_cwd, tool: tool_name, first_use: false };
        let v = decide(ProfileName::Builder, &builder(), std::slice::from_ref(rule), &request);
        assert_eq!(v.decision == Decision::Allow, applies, "{rule:?} for {request:?}");
    }
}

#[test]
fn a_decision_word_the_gate_does_not_know_is_a_deny() {
    let word: Decision = serde_json::from_str("\"allow_everything\"").unwrap();
    assert_eq!(word, Decision::Deny);
    assert_eq!(serde_json::from_str::<Decision>("\"ALLOW\"").unwrap(), Decision::Deny, "case matters: an allow in the wrong case is not an allow");
    assert_eq!(serde_json::from_str::<Decision>("\"allow\"").unwrap(), Decision::Allow);
    assert_eq!(serde_json::from_str::<Decision>("\"ask\"").unwrap(), Decision::Ask);
    assert_eq!(serde_json::to_string(&Decision::Deny).unwrap(), "\"deny\"");
}

// ---- the rules file -------------------------------------------------------------------------------------------------

struct Dir(PathBuf);

impl Dir {
    fn new(tag: &str) -> Dir {
        let dir = std::env::temp_dir().join(format!("gate-rules-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Dir(dir)
    }

    fn file(&self) -> PathBuf {
        rules_path(&self.0)
    }

    fn put(&self, text: &str) {
        std::fs::create_dir_all(self.file().parent().unwrap()).unwrap();
        std::fs::write(self.file(), text).unwrap();
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn unusable(loaded: Loaded) -> String {
    match loaded {
        Loaded::Unusable(why) => why,
        other => panic!("the file was not refused: {other:?}"),
    }
}

#[test]
fn research_reads_and_searches_and_does_not_edit_or_run_a_command() {
    let spec = research();
    assert_eq!(ProfileName::Research.word(), "research");
    assert_eq!(verdict(ProfileName::Research, &spec, &[], "Read").0, Decision::Allow);
    assert_eq!(verdict(ProfileName::Research, &spec, &[], "WebSearch").0, Decision::Allow);
    assert_eq!(verdict(ProfileName::Research, &spec, &[], "WebFetch").0, Decision::Allow);
    assert_eq!(verdict(ProfileName::Research, &spec, &[], "Edit").0, Decision::Deny);
    assert_eq!(verdict(ProfileName::Research, &spec, &[], "Write").0, Decision::Deny);
    assert_eq!(verdict(ProfileName::Research, &spec, &[], "Bash").0, Decision::Deny);
    assert_eq!(verdict(ProfileName::Research, &spec, &[], "PowerShell").0, Decision::Deny);
    assert_eq!(verdict(ProfileName::Research, &spec, &[], "mcp__dream-command__send_task").0, Decision::Allow);
    assert_eq!(verdict(ProfileName::Research, &spec, &[], "SomeNewTool").0, Decision::Deny);
    let rules = Rules { profile: ProfileName::Research, ..Rules::default() };
    let text = serde_json::to_string(&rules).unwrap();
    assert!(text.contains("\"profile\":\"research\""), "{text}");
    assert_eq!(serde_json::from_str::<Rules>(&text).unwrap().profile, ProfileName::Research);
}

#[test]
fn no_file_means_the_reviewer_and_no_rules() {
    let dir = Dir::new("missing");
    match load(&dir.file()) {
        Loaded::Missing(rules) => {
            assert_eq!(rules.profile, ProfileName::Reviewer);
            assert!(rules.rules.is_empty());
            assert_eq!(rules.profile_spec(), reviewer());
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn rules_are_written_and_read_back_exactly_and_the_file_is_in_the_app_data_gate_folder() {
    let dir = Dir::new("roundtrip");
    assert!(dir.file().ends_with(std::path::Path::new("gate").join("rules.json")));
    let rules = Rules {
        version: RULES_VERSION,
        profile: ProfileName::Custom,
        // an agent_tools entry is part of what is written: a file read back fills in that one entry when it is missing (a file from before
        // the capability), so a profile kept without it would not read back as it was
        custom: ProfileSpec { capabilities: [(Capability::ReadFiles, Decision::Allow), (Capability::GitPush, Decision::Deny), (Capability::AgentTools, Decision::Deny), (Capability::Handoffs, Decision::Deny)].into_iter().collect(), unknown_tools: Decision::Ask },
        rules: vec![
            rule("a", tool("Bash"), Decision::Allow, Scope::Project("C:/work/app".into())),
            rule("b", Target::Capability(Capability::Network), Decision::Deny, Scope::User),
        ],
    };
    save(&dir.file(), &rules).unwrap();
    assert_eq!(load(&dir.file()), Loaded::Ok(rules.clone()));
    assert_eq!(rules.profile_spec(), rules.custom);
    assert!(std::fs::read_dir(dir.file().parent().unwrap()).unwrap().count() == 1, "no temporary file is left");
}

#[test]
fn a_file_that_cannot_be_understood_is_unusable_and_says_why() {
    let dir = Dir::new("bad");
    for (what, text, said) in [
        ("not JSON", "this is not json", "not valid"),
        ("an empty file", "", "not valid"),
        ("a field it does not know", r#"{"version":1,"profile":"builder","custom":{"capabilities":{},"unknown_tools":"ask"},"rules":[],"extra":1}"#, "extra"),
        ("a profile it does not know", r#"{"version":1,"profile":"admin","rules":[]}"#, "admin"),
        ("a capability it does not know", r#"{"version":1,"profile":"custom","custom":{"capabilities":{"run_command":"allow"},"unknown_tools":"ask"},"rules":[]}"#, "run_command"),
        ("another version", r#"{"version":2,"profile":"builder","rules":[]}"#, "version 2"),
        ("no version", r#"{"profile":"builder","rules":[]}"#, "version"),
        ("a rule with no id", r#"{"version":1,"profile":"builder","rules":[{"id":" ","target":{"tool":"Bash"},"decision":"allow","scope":{"kind":"user"},"set_at":"x","set_by":"owner"}]}"#, "no id"),
        ("a rule for no tool", r#"{"version":1,"profile":"builder","rules":[{"id":"r","target":{"tool":""},"decision":"allow","scope":{"kind":"user"},"set_at":"x","set_by":"owner"}]}"#, "no tool"),
        ("a session rule", r#"{"version":1,"profile":"builder","rules":[{"id":"r","target":{"tool":"Bash"},"decision":"allow","scope":{"kind":"session","value":"s1"},"set_at":"x","set_by":"owner"}]}"#, "session scope"),
        ("a project rule with no folder", r#"{"version":1,"profile":"builder","rules":[{"id":"r","target":{"tool":"Bash"},"decision":"allow","scope":{"kind":"project","value":" "},"set_at":"x","set_by":"owner"}]}"#, "no folder"),
        ("a rule that does not say who set it", r#"{"version":1,"profile":"builder","rules":[{"id":"r","target":{"tool":"Bash"},"decision":"allow","scope":{"kind":"user"},"set_at":"","set_by":"owner"}]}"#, "when and by whom"),
        (
            "two rules with one id",
            r#"{"version":1,"profile":"builder","rules":[{"id":"r","target":{"tool":"Bash"},"decision":"allow","scope":{"kind":"user"},"set_at":"x","set_by":"o"},{"id":"r","target":{"tool":"Edit"},"decision":"deny","scope":{"kind":"user"},"set_at":"x","set_by":"o"}]}"#,
            "more than one rule",
        ),
    ] {
        dir.put(text);
        let why = unusable(load(&dir.file()));
        assert!(why.contains(said), "{what}: {why}");
    }
}

#[test]
fn a_profile_that_is_custom_with_no_custom_profile_in_the_file_asks_about_everything() {
    let dir = Dir::new("custom-default");
    dir.put(r#"{"version":1,"profile":"custom"}"#);
    let Loaded::Ok(rules) = load(&dir.file()) else { panic!("it was refused") };
    assert_eq!(rules.custom, custom_default());
    assert_eq!(rules.profile_spec(), custom_default());
    for tool_name in ["Read", "Edit", "Bash", "WebFetch", "SomeNewTool"] {
        assert_eq!(verdict(rules.profile, &rules.profile_spec(), &rules.rules, tool_name).0, Decision::Ask, "{tool_name}");
    }
}

#[test]
fn a_rules_file_written_before_agent_tools_existed_is_read_with_them_asked_and_the_version_is_still_one() {
    // the file as the build before this capability wrote it: a Custom profile in use, seven capabilities, version 1
    let dir = Dir::new("pre-agent-tools");
    dir.put(r#"{"version":1,"profile":"custom","custom":{"capabilities":{"read_files":"allow","edit_files":"ask","run_commands":"ask","network":"deny","git_commit":"ask","git_push":"deny","dream_studio":"ask"},"unknown_tools":"deny"},"rules":[]}"#);
    let Loaded::Ok(rules) = load(&dir.file()) else { panic!("an older file was refused: {:?}", load(&dir.file())) };
    assert_eq!(RULES_VERSION, 1, "no version bump: a bump makes every stored file unusable");
    assert_eq!(rules.version, 1);
    let spec = rules.profile_spec();
    assert_eq!(spec.policy(Capability::AgentTools), Decision::Ask);
    assert_eq!(verdict(rules.profile, &spec, &rules.rules, "Task").0, Decision::Ask, "the CLI's own working tools are asked, not silently denied");
    // what the owner had set is untouched
    assert_eq!(spec.policy(Capability::ReadFiles), Decision::Allow);
    assert_eq!(spec.policy(Capability::Network), Decision::Deny);
    assert_eq!(spec.unknown_tools, Decision::Deny);
    // the same file with the owner's own entry says what the owner said
    dir.put(r#"{"version":1,"profile":"custom","custom":{"capabilities":{"read_files":"allow","agent_tools":"deny"},"unknown_tools":"ask"},"rules":[]}"#);
    let Loaded::Ok(written) = load(&dir.file()) else { panic!("refused") };
    assert_eq!(written.profile_spec().policy(Capability::AgentTools), Decision::Deny, "an entry the owner wrote is kept");
    // and what is saved afterwards holds the entry, so the file is no longer in the older shape
    save(&dir.file(), &rules).unwrap();
    assert!(std::fs::read_to_string(dir.file()).unwrap().contains("agent_tools"));
    assert_eq!(load(&dir.file()), Loaded::Ok(rules));
}

#[test]
fn a_field_a_rule_or_a_custom_profile_does_not_know_makes_the_file_unusable() {
    let dir = Dir::new("rule-extra");
    dir.put(r#"{"version":1,"profile":"builder","rules":[{"id":"r","target":{"tool":"Bash"},"decision":"allow","scope":{"kind":"user"},"set_at":"x","set_by":"o","expires":"never"}]}"#);
    assert!(unusable(load(&dir.file())).contains("expires"));
    dir.put(r#"{"version":1,"profile":"custom","custom":{"capabilities":{"read_files":"allow"},"unknown_tools":"ask","note":"x"},"rules":[]}"#);
    assert!(unusable(load(&dir.file())).contains("note"));
    dir.put(r#"{"version":1,"profile":"builder","rules":[{"id":"r","target":{"tool":"Bash","extra":1},"decision":"allow","scope":{"kind":"user"},"set_at":"x","set_by":"o"}]}"#);
    assert!(!matches!(load(&dir.file()), Loaded::Ok(_)));
}

#[test]
fn rules_that_would_be_larger_than_the_limit_are_not_written() {
    let dir = Dir::new("save-large");
    let big = Rules {
        rules: (0..6000).map(|n| rule(&format!("rule-{n:06}-{}", "x".repeat(40)), tool("Bash"), Decision::Ask, Scope::Project(format!("C:/work/{}", "p".repeat(60))))).collect(),
        ..Rules::default()
    };
    let error = save(&dir.file(), &big).unwrap_err();
    assert!(error.contains("larger than") && error.contains("not saved"), "{error}");
    assert!(!dir.file().exists(), "nothing was written");
}

#[test]
fn a_decision_word_that_is_not_one_of_the_three_in_the_file_is_read_as_a_deny_not_as_an_error() {
    let dir = Dir::new("typo");
    dir.put(r#"{"version":1,"profile":"builder","rules":[{"id":"r","target":{"tool":"Bash"},"decision":"alow","scope":{"kind":"user"},"set_at":"x","set_by":"owner"}]}"#);
    let Loaded::Ok(rules) = load(&dir.file()) else { panic!("it was refused") };
    assert_eq!(rules.rules[0].decision, Decision::Deny);
    assert_eq!(verdict(rules.profile, &rules.profile_spec(), &rules.rules, "Bash").0, Decision::Deny, "a typo in an allow denies, it never allows");
}

#[test]
fn a_file_that_cannot_even_be_looked_at_is_unusable_and_not_a_missing_one() {
    // a path with a NUL in it cannot be asked about: the error is not "not found", so it is not "no file"
    let dir = Dir::new("nul");
    let path = dir.file().with_file_name("rules\0.json");
    let why = unusable(load(&path));
    assert!(why.contains("could not be looked at"), "{why}");
}

#[cfg(windows)]
#[test]
fn a_file_that_another_program_holds_so_that_it_cannot_be_read_is_unusable_and_not_a_missing_one() {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = Dir::new("locked");
    dir.put(r#"{"version":1,"profile":"builder","rules":[{"id":"deny-bash","target":{"tool":"Bash"},"decision":"deny","scope":{"kind":"user"},"set_at":"x","set_by":"o"}]}"#);
    // held with no sharing at all, so that opening it to read fails although it is there
    let _held = std::fs::OpenOptions::new().read(true).share_mode(0).open(dir.file()).unwrap();
    let why = unusable(load(&dir.file()));
    assert!(why.contains("could not be read"), "{why}");
}

#[cfg(unix)]
#[test]
fn a_file_that_cannot_be_read_for_want_of_permission_is_unusable_and_not_a_missing_one() {
    use std::os::unix::fs::PermissionsExt;
    let dir = Dir::new("unreadable");
    dir.put(r#"{"version":1,"profile":"builder","rules":[]}"#);
    std::fs::set_permissions(dir.file(), std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::File::open(dir.file()).is_ok() {
        // a program that may read anything (root) cannot make the file unreadable: there is nothing to show
        return;
    }
    let why = unusable(load(&dir.file()));
    assert!(why.contains("could not be read"), "{why}");
    std::fs::set_permissions(dir.file(), std::fs::Permissions::from_mode(0o600)).unwrap();
}

#[test]
fn a_file_over_the_limit_is_unusable_and_is_not_read_in_part() {
    let dir = Dir::new("large");
    dir.put(&" ".repeat(MAX_RULES_BYTES as usize + 1));
    assert!(unusable(load(&dir.file())).contains("too large"));
    // a folder where the file should be
    let dir = Dir::new("folder");
    std::fs::create_dir_all(dir.file()).unwrap();
    assert!(unusable(load(&dir.file())).contains("not a file"));
}

#[test]
fn rules_that_could_not_be_read_back_are_never_written_and_a_failed_write_leaves_the_old_file() {
    let dir = Dir::new("save-refused");
    let good = Rules { profile: ProfileName::Builder, ..Rules::default() };
    save(&dir.file(), &good).unwrap();
    let before = std::fs::read(dir.file()).unwrap();
    for bad in [
        Rules { version: 9, ..good.clone() },
        Rules { rules: vec![rule("x", tool("Bash"), Decision::Allow, Scope::Session("s1".into()))], ..good.clone() },
        Rules { rules: vec![rule("", tool("Bash"), Decision::Allow, Scope::User)], ..good.clone() },
    ] {
        let error = save(&dir.file(), &bad).unwrap_err();
        assert!(error.contains("not saved"), "{error}");
        assert_eq!(std::fs::read(dir.file()).unwrap(), before);
    }
    // the place for the new file is taken by a folder, so the write fails and the old file stays
    std::fs::create_dir_all(dir.file().with_file_name("rules.json.saving")).unwrap();
    let error = save(&dir.file(), &Rules { profile: ProfileName::Custom, ..good.clone() }).unwrap_err();
    assert!(error.contains("not saved"), "{error}");
    assert_eq!(std::fs::read(dir.file()).unwrap(), before);
    assert_eq!(load(&dir.file()), Loaded::Ok(good));
}

// ---- the CLI's own working tools (work order f8ee51bb) --------------------------------------------------------------

/// What the owner left out on purpose: each is unknown to the gate, so the profile's answer for an unknown tool applies.
const LEFT_OUT: [&str; 14] = [
    "ExitPlanMode", "EnterPlanMode", "AskUserQuestion", "Monitor", "ScheduleWakeup", "CronCreate", "CronDelete", "CronList", "EnterWorktree", "ExitWorktree", "SendMessage", "Workflow", "RemoteTrigger",
    "mcp__example_connector__search",
];

#[test]
fn the_tools_left_out_of_agent_tools_are_unknown_to_the_gate() {
    for name in LEFT_OUT {
        assert_eq!(capability_of(name), None, "{name}");
    }
}

#[test]
fn the_cli_working_tools_are_allowed_by_the_reviewer_and_the_builder_and_asked_by_a_fresh_custom_profile_and_the_left_out_ones_are_not() {
    let tools = ["Task", "Agent", "Skill", "ToolSearch", "TodoWrite", "TaskCreate", "TaskUpdate", "TaskList", "TaskGet", "TaskOutput", "TaskStop"];
    for name in tools {
        assert_eq!(capability_of(name), Some(Capability::AgentTools), "{name}");
        assert_eq!(verdict(ProfileName::Reviewer, &reviewer(), &[], name), (Decision::Allow, Why::Profile { profile: ProfileName::Reviewer, capability: Some(Capability::AgentTools) }), "{name}");
        assert_eq!(verdict(ProfileName::Builder, &builder(), &[], name).0, Decision::Allow, "{name}");
        assert_eq!(verdict(ProfileName::Custom, &custom_default(), &[], name).0, Decision::Ask, "{name}");
    }
    // a tool left out keeps the answer for a tool the gate does not know: denied by the Reviewer, asked by the Builder
    for name in LEFT_OUT {
        assert_eq!(verdict(ProfileName::Reviewer, &reviewer(), &[], name).0, Decision::Deny, "{name}");
        assert_eq!(verdict(ProfileName::Builder, &builder(), &[], name).0, Decision::Ask, "{name}");
    }
}

#[test]
fn powershell_is_a_command_like_bash_for_every_profile_and_the_git_hold() {
    assert_eq!(verdict(ProfileName::Reviewer, &reviewer(), &[], "PowerShell").0, Decision::Ask, "the Reviewer asks about a command, it does not deny a shell it has not heard of");
    assert_eq!(verdict(ProfileName::Builder, &builder(), &[], "PowerShell").0, Decision::Ask);
    let mut spec = builder();
    spec.capabilities.insert(Capability::RunCommands, Decision::Allow);
    assert_eq!(verdict(ProfileName::Builder, &spec, &[], "PowerShell"), (Decision::Ask, Why::GitHeld), "a shell may commit or push: held like Bash");
    // a rule for the command capability reaches the shell too, so a deny of commands is not stepped round by the other shell
    let deny = [rule("no-commands", Target::Capability(Capability::RunCommands), Decision::Deny, Scope::User)];
    assert_eq!(verdict(ProfileName::Builder, &builder(), &deny, "PowerShell").0, Decision::Deny);
}

#[test]
fn a_profile_stored_before_agent_tools_existed_reads_them_as_ask_and_a_rule_works_on_it_as_on_any_ask() {
    // a Custom profile as it was written with seven capabilities: the capability it has no entry for is read as an ask (what a fresh
    // Custom profile says), never an allow and no longer a silent deny of the CLI's own working tools
    let old: ProfileSpec = serde_json::from_str(
        r#"{"capabilities":{"read_files":"allow","edit_files":"allow","run_commands":"ask","network":"ask","git_commit":"ask","git_push":"deny","dream_studio":"ask"},"unknown_tools":"ask"}"#,
    )
    .expect("the stored profile is still read");
    // the key a stored file would hold for it is the capability's word, and the profile above is the shape those files have
    assert_eq!(serde_json::to_string(&Capability::AgentTools).unwrap(), "\"agent_tools\"");
    assert_eq!(old.policy(Capability::AgentTools), Decision::Ask);
    assert_eq!(verdict(ProfileName::Custom, &old, &[], "Task").0, Decision::Ask);
    // only that capability is filled in: every other one the profile does not list is still a deny, and what it lists is kept
    let sparse: ProfileSpec = serde_json::from_str(r#"{"capabilities":{"read_files":"allow"},"unknown_tools":"ask"}"#).unwrap();
    assert_eq!(sparse.policy(Capability::AgentTools), Decision::Ask);
    assert_eq!(sparse.policy(Capability::EditFiles), Decision::Deny, "a capability the profile does not list and that is not agent_tools is still a deny");
    assert_eq!(sparse.policy(Capability::ReadFiles), Decision::Allow);
    // an entry the owner wrote is never replaced, whichever way it says
    for word in ["allow", "ask", "deny"] {
        let text = format!(r#"{{"capabilities":{{"agent_tools":"{word}"}},"unknown_tools":"ask"}}"#);
        let written: ProfileSpec = serde_json::from_str(&text).unwrap();
        let expected = match word {
            "allow" => Decision::Allow,
            "ask" => Decision::Ask,
            _ => Decision::Deny,
        };
        assert_eq!(written.policy(Capability::AgentTools), expected, "an agent_tools entry of {word} is kept");
    }
    let allow = [rule("task-ok", Target::Capability(Capability::AgentTools), Decision::Allow, Scope::User)];
    assert_eq!(verdict(ProfileName::Custom, &old, &allow, "Task").0, Decision::Allow, "an allow rule opens an ask, as it does for every capability");
    let deny_rule = [rule("task-no", Target::Capability(Capability::AgentTools), Decision::Deny, Scope::User)];
    assert_eq!(verdict(ProfileName::Custom, &old, &deny_rule, "Task").0, Decision::Deny, "a rule can still tighten it");
    // and in the built-in profile a rule that denies or asks wins as it does for any capability
    let deny = [rule("no-agents", Target::Capability(Capability::AgentTools), Decision::Deny, Scope::User)];
    assert_eq!(verdict(ProfileName::Builder, &builder(), &deny, "Task").0, Decision::Deny);
    let asking = [rule("ask-agents", Target::Capability(Capability::AgentTools), Decision::Ask, Scope::User)];
    assert_eq!(verdict(ProfileName::Reviewer, &reviewer(), &asking, "Skill").0, Decision::Ask);
    assert_eq!(verdict(ProfileName::Reviewer, &reviewer(), &asking, "Read").0, Decision::Allow, "and only for that capability");
}

// ---- the hand-off tools (ADR 0022) ----------------------------------------------------------------------------------

const HANDOFF_TOOLS: [&str; 4] = ["mcp__dream-command__send_task", "mcp__dream-command__read_handoff", "mcp__dream-command__reply", "mcp__dream-command__check_replies"];

#[test]
fn the_hand_off_tools_are_a_capability_of_their_own_placed_by_the_servers_name_and_near_names_are_not() {
    for name in HANDOFF_TOOLS {
        assert_eq!(capability_of(name), Some(Capability::Handoffs), "{name}");
    }
    // any tool of that server, and only that server: the prefix is the whole of `mcp__dream-command__`
    assert_eq!(capability_of("mcp__dream-command__anything_else"), Some(Capability::Handoffs));
    for near in ["mcp__dream_command__send_task", "mcp__dream-commandx__send_task", "mcp__dream-command_send_task", "MCP__DREAM-COMMAND__send_task", "mcp__dream-command", "dream-command__send_task", "mcp__claude_ai_dream-command__send_task"] {
        assert_eq!(capability_of(near), None, "{near}");
    }
    // the other Dream-named servers keep their own capability
    assert_eq!(capability_of("mcp__dream-studio__get_project_state"), Some(Capability::DreamStudio));
    assert_eq!(serde_json::to_string(&Capability::Handoffs).unwrap(), "\"handoffs\"");
}

#[test]
fn the_reviewer_and_the_builder_allow_a_hand_off_and_a_fresh_custom_profile_asks_and_a_rule_can_tighten_it() {
    for name in HANDOFF_TOOLS {
        assert_eq!(verdict(ProfileName::Reviewer, &reviewer(), &[], name), (Decision::Allow, Why::Profile { profile: ProfileName::Reviewer, capability: Some(Capability::Handoffs) }), "{name}");
        assert_eq!(verdict(ProfileName::Builder, &builder(), &[], name).0, Decision::Allow, "{name}");
        assert_eq!(verdict(ProfileName::Custom, &custom_default(), &[], name).0, Decision::Ask, "{name}");
    }
    let deny = [rule("no-handoffs", Target::Capability(Capability::Handoffs), Decision::Deny, Scope::User)];
    assert_eq!(verdict(ProfileName::Builder, &builder(), &deny, HANDOFF_TOOLS[0]).0, Decision::Deny);
    assert_eq!(verdict(ProfileName::Builder, &builder(), &deny, "Read").0, Decision::Allow, "and only for that capability");
    let one = [rule("no-send", tool(HANDOFF_TOOLS[0]), Decision::Deny, Scope::User)];
    assert_eq!(verdict(ProfileName::Builder, &builder(), &one, HANDOFF_TOOLS[0]).0, Decision::Deny, "a rule can name one tool");
    assert_eq!(verdict(ProfileName::Builder, &builder(), &one, HANDOFF_TOOLS[2]).0, Decision::Allow);
    let ask = [rule("ask-handoffs", Target::Capability(Capability::Handoffs), Decision::Ask, Scope::User)];
    assert_eq!(verdict(ProfileName::Reviewer, &reviewer(), &ask, HANDOFF_TOOLS[1]).0, Decision::Ask);
}

#[test]
fn a_profile_stored_before_hand_offs_existed_reads_them_as_ask_and_an_entry_the_owner_wrote_is_kept() {
    // the profile of the file the app wrote before this capability: eight entries, the last of them agent_tools
    let old: ProfileSpec = serde_json::from_str(
        r#"{"capabilities":{"read_files":"allow","edit_files":"allow","run_commands":"ask","network":"ask","git_commit":"ask","git_push":"deny","dream_studio":"ask","agent_tools":"allow"},"unknown_tools":"ask"}"#,
    )
    .expect("the stored profile is still read");
    assert_eq!(old.policy(Capability::Handoffs), Decision::Ask, "never an allow, and not a silent deny of a tool the session was just given");
    assert_eq!(old.policy(Capability::AgentTools), Decision::Allow, "what is listed is kept");
    assert_eq!(verdict(ProfileName::Custom, &old, &[], HANDOFF_TOOLS[0]).0, Decision::Ask);
    for (word, expected) in [("allow", Decision::Allow), ("ask", Decision::Ask), ("deny", Decision::Deny)] {
        let text = format!(r#"{{"capabilities":{{"handoffs":"{word}"}},"unknown_tools":"ask"}}"#);
        let written: ProfileSpec = serde_json::from_str(&text).unwrap();
        assert_eq!(written.policy(Capability::Handoffs), expected, "a handoffs entry of {word} is kept");
    }
    let sparse: ProfileSpec = serde_json::from_str(r#"{"capabilities":{"read_files":"allow"},"unknown_tools":"ask"}"#).unwrap();
    assert_eq!(sparse.policy(Capability::EditFiles), Decision::Deny, "every other capability a profile does not list is still a deny");
}

// ---- the connection tools (ADR 0023 decisions 3 and 11) -----------------------------------------------------------------

const CONNECTION_TOOL: &str = "mcp__dream-command__notion__search";

fn allows_connections() -> ProfileSpec {
    ProfileSpec { capabilities: [(Capability::Connections, Decision::Allow)].into_iter().collect(), unknown_tools: Decision::Deny }
}

fn connection_call(profile: ProfileName, spec: &ProfileSpec, rules: &[Rule], first_use: bool) -> (Decision, Why) {
    let v = decide(profile, spec, rules, &Request { first_use, ..ask(CONNECTION_TOOL) });
    (v.decision, v.why)
}

#[test]
fn a_connection_tool_is_a_capability_of_its_own_and_the_hand_off_tools_are_still_theirs() {
    assert_eq!(capability_of(CONNECTION_TOOL), Some(Capability::Connections));
    assert_eq!(capability_of("mcp__dream-command__a-b__c__d"), Some(Capability::Connections), "the connection is what is before the first two underscores");
    assert_eq!(serde_json::to_string(&Capability::Connections).unwrap(), "\"connections\"");
    for name in HANDOFF_TOOLS {
        assert_eq!(capability_of(name), Some(Capability::Handoffs), "{name}");
    }
    // a name that is not `<connection>__<tool>` is not a connection tool
    for odd in ["mcp__dream-command__notion__", "mcp__dream-command____search", "mcp__dream-command__notion_search"] {
        assert_eq!(capability_of(odd), Some(Capability::Handoffs), "{odd}");
    }
}

#[test]
fn the_first_call_of_an_agent_to_a_connection_is_asked_even_when_the_profile_allows_and_a_later_one_is_not() {
    let spec = allows_connections();
    assert_eq!(connection_call(ProfileName::Custom, &spec, &[], true), (Decision::Ask, Why::FirstUse), "held, as a command is held for git");
    assert_eq!(connection_call(ProfileName::Custom, &spec, &[], false), (Decision::Allow, Why::Profile { profile: ProfileName::Custom, capability: Some(Capability::Connections) }));
    // the hold only tightens an allow: it never opens a deny and does not rename an ask
    let denies = ProfileSpec { capabilities: [(Capability::Connections, Decision::Deny)].into_iter().collect(), unknown_tools: Decision::Allow };
    assert_eq!(connection_call(ProfileName::Custom, &denies, &[], true).0, Decision::Deny);
    let asks = ProfileSpec { capabilities: [(Capability::Connections, Decision::Ask)].into_iter().collect(), unknown_tools: Decision::Allow };
    assert_eq!(connection_call(ProfileName::Custom, &asks, &[], true), (Decision::Ask, Why::Profile { profile: ProfileName::Custom, capability: Some(Capability::Connections) }));
    // and a tool that is not a connection's is not held
    let handoff = decide(ProfileName::Custom, &ProfileSpec { capabilities: [(Capability::Handoffs, Decision::Allow)].into_iter().collect(), unknown_tools: Decision::Deny }, &[], &Request { first_use: true, ..ask(HANDOFF_TOOLS[0]) });
    assert_eq!(handoff.decision, Decision::Allow);
}

#[test]
fn the_built_in_profiles_answer_for_a_connection_tool_as_they_did_when_it_was_an_unknown_tool_and_a_stored_profile_without_the_entry_does_too() {
    for first_use in [true, false] {
        assert_eq!(connection_call(ProfileName::Reviewer, &reviewer(), &[], first_use).0, Decision::Deny, "the Reviewer denied a tool it did not know");
        assert_eq!(connection_call(ProfileName::Builder, &builder(), &[], first_use).0, Decision::Ask);
        assert_eq!(connection_call(ProfileName::Custom, &custom_default(), &[], first_use).0, Decision::Ask);
    }
    // the profile the app wrote before this capability: the entry is read as what the profile says for a tool it does not know
    for (unknown, expected) in [("ask", Decision::Ask), ("deny", Decision::Deny)] {
        let old: ProfileSpec = serde_json::from_str(&format!(r#"{{"capabilities":{{"read_files":"allow","handoffs":"allow"}},"unknown_tools":"{unknown}"}}"#)).unwrap();
        assert_eq!(old.policy(Capability::Connections), expected, "{unknown}");
        assert_eq!(connection_call(ProfileName::Custom, &old, &[], false).0, expected, "{unknown}");
    }
    let written: ProfileSpec = serde_json::from_str(r#"{"capabilities":{"connections":"allow"},"unknown_tools":"deny"}"#).unwrap();
    assert_eq!(written.policy(Capability::Connections), Decision::Allow, "an entry the owner wrote is kept");
}

#[test]
fn a_rule_acts_on_a_connection_tool_as_it_does_on_a_command_held_for_git() {
    let spec = allows_connections();
    let deny = [rule("no-notion", tool(CONNECTION_TOOL), Decision::Deny, Scope::User)];
    assert_eq!(connection_call(ProfileName::Custom, &spec, &deny, true).0, Decision::Deny);
    assert_eq!(connection_call(ProfileName::Custom, &spec, &deny, false).0, Decision::Deny);
    let ask = [rule("ask-connections", Target::Capability(Capability::Connections), Decision::Ask, Scope::User)];
    assert_eq!(connection_call(ProfileName::Custom, &spec, &ask, false).0, Decision::Ask, "a rule that asks tightens an allow");
    let allow = [rule("allow-connections", Target::Capability(Capability::Connections), Decision::Allow, Scope::User)];
    assert_eq!(connection_call(ProfileName::Custom, &spec, &allow, true).0, Decision::Allow, "the owner's own allow rule loosens the held ask, as it loosens any ask");
    assert_eq!(connection_call(ProfileName::Reviewer, &reviewer(), &allow, true).0, Decision::Deny, "and never opens a profile's deny");
}

// ---- a rule that asks about one connection ------------------------------------------------------------------------------

const WRITE_PR: &str = "mcp__dream-command__github-write__create_pull_request";

fn connections_are(decision: Decision) -> ProfileSpec {
    ProfileSpec { capabilities: [(Capability::Connections, decision)].into_iter().collect(), unknown_tools: Decision::Deny }
}

// A rule never opens what the profile denies, and an ask is an opening: the owner could answer it with a yes.
#[test]
fn an_ask_about_a_connection_does_not_open_what_the_profile_denies() {
    let rules = [rule("ask-write", Target::Connection("github-write".into()), Decision::Ask, Scope::User)];
    let (decision, why) = verdict(ProfileName::Custom, &connections_are(Decision::Deny), &rules, WRITE_PR);
    assert_eq!(decision, Decision::Deny);
    assert!(matches!(why, Why::Profile { .. }), "{why:?}");
}

// What no allow can loosen is an ask about a connection and nothing else: an ask about a capability is still turned into an allow
// by an owner's allow-always, as ADR 0019 decision 3(c) says.
#[test]
fn an_ask_about_a_capability_is_still_loosened_by_an_allow_always() {
    let rules = [
        rule("ask-connections", Target::Capability(Capability::Connections), Decision::Ask, Scope::User),
        rule("allow-pr", tool(WRITE_PR), Decision::Allow, Scope::User),
    ];
    assert_eq!(verdict(ProfileName::Custom, &connections_are(Decision::Ask), &rules, WRITE_PR).0, Decision::Allow);
}
