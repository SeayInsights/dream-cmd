//! The approval gate's decision (ADR 0007, 0011 and 0019): pure, so that every answer can be tested and nothing here reads a
//! file, a clock or a log.
//!
//! What decides, in this order:
//! 1. A rule that **denies** the tool, or its capability, in a scope that applies, is a deny. It beats everything.
//! 2. Otherwise the **profile's** answer is the envelope: the policy for the tool's capability (Allow, Ask or Deny), or the
//!    profile's answer for a tool it does not know. A profile's Deny cannot be undone by a rule.
//! 3. A rule that asks tightens an Allow to an Ask. A rule that allows ("allow always") loosens an **Ask** to an Allow and
//!    nothing else: it never opens what the profile denies.
//!    The exception is an ask about one connection by name: no allow loosens it.
//!
//! A decision word that is not allow, ask or deny is a Deny (ADR 0007: an unknown decision is denied); that is the
//! deserializer's rule, so that a file with a typo in it cannot allow anything.
//!
//! What the profile knows about a request is the tool's **name**, so a tool is placed in a capability by its name. A command
//! (`Bash`) is decided by the profile's "run commands" policy and then **held to Ask** unless both git capabilities are Allow,
//! so that a profile that restricts git is never silently bypassed by a command. A tool of one of the owner's connections is held
//! the same way on an agent's **first use** of that connection (`Request::first_use`, ADR 0023 decision 11): an Allow becomes an Ask
//! until the owner has let that agent use that connection. A separate check after this function denies a short list of command
//! shapes and asks when a path leaves the session folder. That check is not part of the profile table.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    Allow,
    Ask,
    /// Also what any other word means.
    #[serde(other)]
    Deny,
}

impl Decision {
    pub fn word(self) -> &'static str {
        match self {
            Decision::Allow => "allow",
            Decision::Ask => "ask",
            Decision::Deny => "deny",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Capability {
    ReadFiles,
    EditFiles,
    RunCommands,
    Network,
    GitCommit,
    GitPush,
    DreamStudio,
    /// The Claude CLI's own working tools: starting a subagent, loading a skill or a deferred tool, its task list (`agent_tools`).
    /// A profile built in memory that lists nothing for it denies it (`ProfileSpec::policy`); a profile read from a file that lists
    /// nothing for it is given an ask (`capabilities_as_stored`), which is what a fresh Custom profile says.
    AgentTools,
    /// The tools Dream Command hosts for an agent's session, for handing work to the agents that answer to it (ADR 0022): any tool
    /// whose name begins `mcp__dream-command__`. A profile read from a file that lists nothing for it is given an ask.
    Handoffs,
    /// The owner's connections, offered to an agent on the same server (ADR 0023): a tool named `mcp__dream-command__<connection>__<tool>`.
    /// A profile that lists nothing for it answers as it does for a tool it does not know, which is what these were before this
    /// capability (`ProfileSpec::policy`). An agent's first call to a connection is asked whatever the profile says (`Request::first_use`).
    Connections,
}

pub const CAPABILITIES: [Capability; 10] = [
    Capability::ReadFiles,
    Capability::EditFiles,
    Capability::RunCommands,
    Capability::Network,
    Capability::GitCommit,
    Capability::GitPush,
    Capability::DreamStudio,
    Capability::AgentTools,
    Capability::Handoffs,
    Capability::Connections,
];

impl Capability {
    pub fn word(self) -> &'static str {
        match self {
            Capability::ReadFiles => "read_files",
            Capability::EditFiles => "edit_files",
            Capability::RunCommands => "run_commands",
            Capability::Network => "network",
            Capability::GitCommit => "git_commit",
            Capability::GitPush => "git_push",
            Capability::DreamStudio => "dream_studio",
            Capability::AgentTools => "agent_tools",
            Capability::Handoffs => "handoffs",
            Capability::Connections => "connections",
        }
    }
}

pub const SERVER_PREFIX: &str = "mcp__dream-command__";

/// The connection a tool belongs to, when the tool is one of a connection's: `mcp__dream-command__<connection>__<tool>`. A
/// connection's name is letters, digits and `-` (the store's rule), so the first two underscores end it; the hand-off tools have
/// none. None for anything else, a name with an empty connection or an empty tool included.
pub fn connection_of(tool: &str) -> Option<&str> {
    let (connection, name) = tool.strip_prefix(SERVER_PREFIX)?.split_once("__")?;
    (!connection.is_empty() && !name.is_empty()).then_some(connection)
}

/// Where a tool belongs, by its name. None for a tool that is not known: the profile's answer for those applies. A name that
/// is merely close (another case, a prefix) is not known.
pub fn capability_of(tool: &str) -> Option<Capability> {
    Some(match tool {
        "Read" | "Glob" | "Grep" | "LS" | "NotebookRead" => Capability::ReadFiles,
        "Edit" | "Write" | "MultiEdit" | "NotebookEdit" => Capability::EditFiles,
        "Bash" | "BashOutput" | "KillShell" | "PowerShell" => Capability::RunCommands,
        "WebFetch" | "WebSearch" => Capability::Network,
        // the CLI's own working tools (work order f8ee51bb): by what they are for they touch no file, no network and no other system themselves (not tried for each); what a
        // subagent or a skill goes on to do is expected to reach the gate as tool calls of its own (seen in part, ADR 0019). Left out on purpose: `ExitPlanMode` (it is
        // the owner's approval of a plan), `AskUserQuestion`, `Monitor` (it runs a command), `ScheduleWakeup`, `Cron*`,
        // `EnterWorktree`, `SendMessage`, `Workflow` and every connector tool.
        "Task" | "Agent" | "Skill" | "ToolSearch" | "TodoWrite" | "TaskCreate" | "TaskUpdate" | "TaskList" | "TaskGet" | "TaskOutput" | "TaskStop" => Capability::AgentTools,
        _ if tool.starts_with("mcp__dream-studio__") || tool.starts_with("mcp__dream_studio__") => Capability::DreamStudio,
        _ if connection_of(tool).is_some() => Capability::Connections,
        _ if tool.starts_with(SERVER_PREFIX) => Capability::Handoffs,
        _ => return None,
    })
}

/// A profile: what each capability may do, and what a tool the gate does not know may do.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileSpec {
    #[serde(deserialize_with = "capabilities_as_stored")]
    pub capabilities: BTreeMap<Capability, Decision>,
    pub unknown_tools: Decision,
}

/// Reads a stored profile's capabilities. A profile written before `agent_tools` existed has no entry for it, and a capability a
/// profile does not list is a deny, so it would have kept denying the CLI's own working tools with nothing to say why. That entry
/// alone (and `handoffs`, ADR 0022) is read as an ask, which is what a fresh Custom profile says; an entry the owner wrote is never replaced, and every other
/// capability a profile does not list is still a deny. There is no rules-file version for this: a bump would make every stored file
/// unusable.
fn capabilities_as_stored<'de, D>(deserializer: D) -> Result<BTreeMap<Capability, Decision>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let mut capabilities = BTreeMap::<Capability, Decision>::deserialize(deserializer)?;
    capabilities.entry(Capability::AgentTools).or_insert(Decision::Ask);
    capabilities.entry(Capability::Handoffs).or_insert(Decision::Ask);
    Ok(capabilities)
}

impl ProfileSpec {
    /// A capability the profile does not list is a Deny, except `connections`: a profile written before it existed said nothing
    /// about those tools but what it said for a tool it does not know, and that stays their answer until the owner writes an entry.
    pub fn policy(&self, capability: Capability) -> Decision {
        let unlisted = if capability == Capability::Connections { self.unknown_tools } else { Decision::Deny };
        self.capabilities.get(&capability).copied().unwrap_or(unlisted)
    }

    fn of(entries: [(Capability, Decision); 10], unknown_tools: Decision) -> ProfileSpec {
        ProfileSpec { capabilities: entries.into_iter().collect(), unknown_tools }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProfileName {
    Reviewer,
    Builder,
    Research,
    Custom,
}

impl ProfileName {
    pub fn word(self) -> &'static str {
        match self {
            ProfileName::Reviewer => "reviewer",
            ProfileName::Builder => "builder",
            ProfileName::Research => "research",
            ProfileName::Custom => "custom",
        }
    }
}

/// The built-in Reviewer: reads, and nothing that changes anything without a person saying so. Edits, the network, git and a
/// tool it does not know are denied; commands and Dream Studio are asked; the CLI's own working tools are allowed.
pub fn reviewer() -> ProfileSpec {
    use Capability::*;
    use Decision::*;
    ProfileSpec::of(
        [(ReadFiles, Allow), (EditFiles, Deny), (RunCommands, Ask), (Network, Deny), (GitCommit, Deny), (GitPush, Deny), (DreamStudio, Ask), (AgentTools, Allow), (Handoffs, Allow), (Connections, Deny)],
        Deny,
    )
}

/// The built-in Builder: reads and edits freely. Commands, the network, a commit, Dream Studio and a tool it does not know are
/// asked; the CLI's own working tools are allowed; a push is denied until the owner changes it.
pub fn builder() -> ProfileSpec {
    use Capability::*;
    use Decision::*;
    ProfileSpec::of(
        [(ReadFiles, Allow), (EditFiles, Allow), (RunCommands, Ask), (Network, Ask), (GitCommit, Ask), (GitPush, Deny), (DreamStudio, Ask), (AgentTools, Allow), (Handoffs, Allow), (Connections, Ask)],
        Ask,
    )
}

/// The built-in Research profile: read, search, and hand work on. Edits, commands, git, and connections are denied.
/// Dream Studio is asked. A tool it does not know is denied.
pub fn research() -> ProfileSpec {
    use Capability::*;
    use Decision::*;
    ProfileSpec::of(
        [(ReadFiles, Allow), (EditFiles, Deny), (RunCommands, Deny), (Network, Allow), (GitCommit, Deny), (GitPush, Deny), (DreamStudio, Ask), (AgentTools, Allow), (Handoffs, Allow), (Connections, Deny)],
        Deny,
    )
}

/// The spec for a stored profile name. `custom` is the spec in the rules file. The others are fixed.
pub fn named_spec(name: ProfileName, custom: &ProfileSpec) -> ProfileSpec {
    match name {
        ProfileName::Reviewer => reviewer(),
        ProfileName::Builder => builder(),
        ProfileName::Research => research(),
        ProfileName::Custom => custom.clone(),
    }
}

/// What a Custom profile is until the owner changes it: everything asked.
pub fn custom_default() -> ProfileSpec {
    use Capability::*;
    use Decision::*;
    ProfileSpec::of(
        [(ReadFiles, Ask), (EditFiles, Ask), (RunCommands, Ask), (Network, Ask), (GitCommit, Ask), (GitPush, Ask), (DreamStudio, Ask), (AgentTools, Ask), (Handoffs, Ask), (Connections, Ask)],
        Ask,
    )
}

/// What a rule is about: one tool by its exact name, every tool of a capability, or every tool of one connection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Target {
    Tool(String),
    Capability(Capability),
    /// Every tool of the connection with this name, in any case (the connections service reads a name that way). An Ask rule on
    /// one is asked on every call, which the first-use ask is not: it stops once the owner has allowed the first. No allow rule
    /// loosens it (a deny still refuses).
    Connection(String),
}

/// Where a rule applies (ADR 0007: "allow always" carries an explicit scope). A session rule lives as long as the session and
/// is never written to the file; a project rule applies to the sessions in that folder; a user rule applies to all.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case", deny_unknown_fields)]
pub enum Scope {
    Session(String),
    Project(String),
    User,
}

impl Scope {
    /// The words the audit log and the page use: `session:<id>`, `project:<folder>`, `user`.
    pub fn word(&self) -> String {
        match self {
            Scope::Session(id) => format!("session:{id}"),
            Scope::Project(folder) => format!("project:{folder}"),
            Scope::User => "user".to_string(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub id: String,
    pub target: Target,
    pub decision: Decision,
    pub scope: Scope,
    /// When and by whom it was set (RFC 3339, UTC; the owner).
    pub set_at: String,
    pub set_by: String,
}

/// What a request is, as far as the gate knows.
impl Rule {
    /// What the rule is about, in words for the audit log and the page.
    pub fn target_text(&self) -> String {
        match &self.target {
            Target::Tool(name) => format!("tool {name}"),
            Target::Capability(c) => format!("capability {}", c.word()),
            Target::Connection(name) => format!("connection {name}"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request<'a> {
    pub session_id: &'a str,
    /// The folder the session runs in: what a project rule is matched against.
    pub cwd: &'a str,
    pub tool: &'a str,
    /// For a connection's tool: that this agent has not yet been let use that connection by the owner, or that nobody can say it
    /// has (ADR 0023 decision 11). The gate works it out; it means nothing for any other tool.
    pub first_use: bool,
}

/// Why the decision is what it is: kept in the audit record and shown to the owner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Why {
    /// The profile's policy for the tool's capability (or its answer for an unknown tool).
    Profile { profile: ProfileName, capability: Option<Capability> },
    /// A rule decided it, by id.
    Rule { id: String, scope: String },
    /// A command was held to Ask because a git capability is not Allow (see the module's note).
    GitHeld,
    /// A connection's tool was held to Ask because the agent has not yet been let use that connection (ADR 0023 decision 11).
    FirstUse,
    /// The rules file could not be read or understood, so everything is denied.
    RulesUnreadable(String),
    /// The argument check denied or asked. The words are this crate's, not the argument.
    Shape(String),
}

impl Why {
    pub fn text(&self) -> String {
        match self {
            Why::Profile { profile, capability: Some(c) } => format!("profile {} sets {}", profile.word(), c.word()),
            Why::Profile { profile, capability: None } => format!("profile {} sets tools it does not know", profile.word()),
            Why::Rule { id, scope } => format!("rule {id} ({scope})"),
            Why::GitHeld => "a command may be a git commit or push, and the profile does not allow both".to_string(),
            Why::FirstUse => "this agent has not yet been allowed to use this connection, and the first use is always asked".to_string(),
            Why::RulesUnreadable(reason) => format!("the rules file is unusable, so everything is denied: {reason}"),
            Why::Shape(reason) => reason.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verdict {
    pub decision: Decision,
    pub why: Why,
}

fn applies(scope: &Scope, request: &Request) -> bool {
    match scope {
        Scope::User => true,
        Scope::Session(id) => id == request.session_id,
        Scope::Project(folder) => folder == request.cwd,
    }
}

fn is_about(target: &Target, request: &Request, capability: Option<Capability>) -> bool {
    match target {
        Target::Tool(name) => name == request.tool,
        Target::Capability(c) => Some(*c) == capability,
        Target::Connection(name) => connection_of(request.tool).is_some_and(|c| c.eq_ignore_ascii_case(name)),
    }
}

/// The decision for a request, from the profile and the rules. See the module's note for the order.
pub fn decide(profile_name: ProfileName, profile: &ProfileSpec, rules: &[Rule], request: &Request) -> Verdict {
    let capability = capability_of(request.tool);
    let matching: Vec<&Rule> = rules.iter().filter(|r| applies(&r.scope, request) && is_about(&r.target, request, capability)).collect();

    // 1. a deny rule beats everything, and the first one (in the order of the file) is the one named
    if let Some(rule) = matching.iter().find(|r| r.decision == Decision::Deny) {
        return Verdict { decision: Decision::Deny, why: Why::Rule { id: rule.id.clone(), scope: rule.scope.word() } };
    }

    // 2. the profile is the envelope
    let (mut decision, mut why) = match capability {
        Some(c) => (profile.policy(c), Why::Profile { profile: profile_name, capability: Some(c) }),
        None => (profile.unknown_tools, Why::Profile { profile: profile_name, capability: None }),
    };
    if capability == Some(Capability::RunCommands) && decision == Decision::Allow {
        let git_open = profile.policy(Capability::GitCommit) == Decision::Allow && profile.policy(Capability::GitPush) == Decision::Allow;
        if !git_open {
            decision = Decision::Ask;
            why = Why::GitHeld;
        }
    }
    if capability == Some(Capability::Connections) && decision == Decision::Allow && request.first_use {
        decision = Decision::Ask;
        why = Why::FirstUse;
    }
    // 3. a rule that asks tightens an Allow; a rule that allows loosens an Ask, and nothing else (a profile's Deny is neither,
    // so no rule opens it)
    // an ask the owner put on a connection is theirs about that connection, so no allow loosens it: not an allow-always on one of its
    // tools, not a rule that allows the capability, not a profile that holds the first use. (A deny, above, still beats it.)
    if decision != Decision::Deny {
        if let Some(rule) = matching.iter().find(|r| r.decision == Decision::Ask && matches!(r.target, Target::Connection(_))) {
            return Verdict { decision: Decision::Ask, why: Why::Rule { id: rule.id.clone(), scope: rule.scope.word() } };
        }
    }
    if decision == Decision::Allow {
        if let Some(rule) = matching.iter().find(|r| r.decision == Decision::Ask) {
            return Verdict { decision: Decision::Ask, why: Why::Rule { id: rule.id.clone(), scope: rule.scope.word() } };
        }
    } else if decision == Decision::Ask {
        if let Some(rule) = matching.iter().find(|r| r.decision == Decision::Allow) {
            return Verdict { decision: Decision::Allow, why: Why::Rule { id: rule.id.clone(), scope: rule.scope.word() } };
        }
    }
    Verdict { decision, why }
}
