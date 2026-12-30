//! The approval gate (work order 8aba9518; ADR 0007, 0011 and 0019): profiles, deterministic allow/ask/deny rules, and a
//! record of every decision in the hash-chained audit log (ADR 0015).
//!
//! `policy` decides (pure), `store` is the rules file (Dream Command's own, read at every decision, failing closed), and this
//! module is the `ApprovalGate` the supervisor calls: it decides, writes the audit record, and tells the supervisor what to do.
//!
//! **A decision that cannot be recorded is not let through.** Allow and Ask are given only after their record is written; a
//! request whose record cannot be written is refused, and the refusal says the audit log is unavailable (a field of the
//! event, not only words), so that it is not mistaken for a rule. A **Deny** is never failed open: it refuses whether or
//! not its record could be written, and says that it could not be. `status` says whether the last write worked, and the
//! owner's repair (`audit_log::repair`) is the way out of a log that no longer verifies.
//!
//! What the audit record holds: the tool's name, the request's id, who decided and why, and, when the backend showed an
//! argument, the sha-256 of that argument. The argument text is not written. The profile still matches the tool's name.
//! `inspect` then denies a short list of command shapes and asks when a path leaves the session folder or a network call
//! names a host that is not a package registry or the git host. That check cannot turn a deny into an allow.

pub mod inspect;
pub mod policy;
pub mod store;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};

use crate::commands::audit_log::{append_split, log_path, now_rfc3339, NewEntry};
use crate::supervisor::approval::{ApprovalGate, ApprovalRequest, CallGrants, ConnectionUse, GateOutcome, Preview, Recheck};
use crate::supervisor::protocol::AlwaysScope;

use policy::{connection_of, decide, named_spec, Decision, ProfileName, Request, Rule, Scope, Target, Verdict, Why, SERVER_PREFIX};
use store::{load, rules_path, save, Loaded};

pub type TimeSource = Arc<dyn Fn() -> String + Send + Sync>;

pub struct Gate {
    rules_file: PathBuf,
    audit_file: PathBuf,
    now: TimeSource,
    /// "Allow always" for one session: kept in memory for as long as the app runs and never written to the file.
    session_rules: Mutex<Vec<Rule>>,
    /// Why the last audit write failed; None when it worked (or nothing was written yet).
    audit_problem: Mutex<Option<String>>,
    counter: AtomicU64,
    /// Which agent the owner has let use which connection, once the connections are open (ADR 0023 decision 11). Until then, and
    /// whenever it cannot be read, no agent has been let use any.
    connection_use: RwLock<Option<Arc<dyn ConnectionUse>>>,
    /// One grant for each call to a connection's tool that this gate let through, which the gateway uses up to run it (ADR 0023 decision 11).
    grants: Arc<CallGrants>,
    /// A profile bound to one session, in place of the profile in the rules file. Empty: every session uses the file.
    session_profiles: Mutex<HashMap<String, ProfileName>>,
    /// An ask the owner already answered for this process: outside the session folder, or one new network host.
    remembered: Mutex<HashSet<String>>,
}

impl Gate {
    /// A gate whose files are in the app's data directory (`gate/rules.json` and `audit/audit.jsonl`).
    pub fn new(app_data_dir: &Path) -> Gate {
        Gate::with_files(rules_path(app_data_dir), log_path(app_data_dir), Arc::new(now_rfc3339))
    }

    pub fn with_files(rules_file: PathBuf, audit_file: PathBuf, now: TimeSource) -> Gate {
        Gate {
            rules_file,
            audit_file,
            now,
            session_rules: Mutex::new(Vec::new()),
            audit_problem: Mutex::new(None),
            counter: AtomicU64::new(0),
            connection_use: RwLock::new(None),
            grants: Arc::new(CallGrants::new()),
            session_profiles: Mutex::new(HashMap::new()),
            remembered: Mutex::new(HashSet::new()),
        }
    }

    /// Why the audit log is unavailable, or None when the last write worked. The Gate page shows it (`overview`), and the supervisor's
    /// `approval_decided` event carries the `audit_unavailable` field.
    pub fn status(&self) -> Option<String> {
        self.audit_problem.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Whether this is the first use of a connection by the agent behind the session: for a tool of a connection, that it was not
    /// found that the owner had let the agent use it. A record that is not attached or cannot be read says "first use".
    fn first_use(&self, request: &ApprovalRequest) -> bool {
        let Some(connection) = connection_of(&request.tool) else { return false };
        let record = self.connection_use.read().unwrap_or_else(|e| e.into_inner()).clone();
        match record.map(|r| r.approved(&request.session_id, connection)) {
            Some(Ok(approved)) => !approved,
            Some(Err(why)) => {
                log::error!("whether session {} was let use connection {connection} could not be read, so it is asked: {why}", request.session_id);
                true
            }
            None => true,
        }
    }

    /// The profile this session is decided by, and that profile's spec. None when the rules file cannot be read.
    fn bound_spec(&self, session_id: &str) -> Option<(policy::ProfileName, policy::ProfileSpec)> {
        match load(&self.rules_file) {
            Loaded::Unusable(_) => None,
            loaded => {
                let rules = loaded.rules()?;
                let bound = self.session_profiles.lock().unwrap_or_else(|e| e.into_inner()).get(session_id).copied();
                let name = bound.unwrap_or(rules.profile);
                let spec = named_spec(name, &rules.custom);
                Some((name, spec))
            }
        }
    }

    /// The decision for a request, from the rules file as it is now and the session rules. Fails closed.
    pub fn verdict(&self, request: &ApprovalRequest) -> Verdict {
        let as_request = Request { session_id: &request.session_id, cwd: &request.cwd, tool: &request.tool, first_use: self.first_use(request) };
        match load(&self.rules_file) {
            Loaded::Unusable(reason) => Verdict { decision: Decision::Deny, why: Why::RulesUnreadable(reason) },
            loaded => {
                let rules = loaded.rules().expect("a usable file has rules");
                let mut all = rules.rules.clone();
                all.extend(self.session_rules.lock().unwrap_or_else(|e| e.into_inner()).iter().cloned());
                let bound = self.session_profiles.lock().unwrap_or_else(|e| e.into_inner()).get(request.session_id.as_str()).copied();
                let name = bound.unwrap_or(rules.profile);
                let spec = named_spec(name, &rules.custom);
                let mut verdict = decide(name, &spec, &all, &as_request);
                self.tighten(&mut verdict, request);
                verdict
            }
        }
    }

    /// The short denylist and the folder and host checks. A deny replaces the profile. An ask replaces only an allow,
    /// and only until the owner has allowed that same kind of ask in this session.
    fn tighten(&self, verdict: &mut Verdict, request: &ApprovalRequest) {
        let Some(argument) = request.argument.as_deref() else { return };
        match inspect::hold(&request.tool, &request.cwd, argument) {
            inspect::Hold::Deny { why } => {
                *verdict = Verdict { decision: Decision::Deny, why: Why::Shape(why.to_string()) };
            }
            inspect::Hold::Ask { key, why } if verdict.decision == Decision::Allow && !self.remembers(&request.session_id, &key) => {
                *verdict = Verdict { decision: Decision::Ask, why: Why::Shape(why.to_string()) };
            }
            _ => {}
        }
    }

    fn remembers(&self, session_id: &str, key: &str) -> bool {
        self.remembered.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).contains(&format!("{session_id}\u{1}{key}"))
    }

    fn remember(&self, request: &ApprovalRequest) {
        let Some(argument) = request.argument.as_deref() else { return };
        if let inspect::Hold::Ask { key, .. } = inspect::hold(&request.tool, &request.cwd, argument) {
            self.remembered.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).insert(format!("{}\u{1}{key}", request.session_id));
        }
    }

    fn with_hash(&self, request: &ApprovalRequest, detail: String) -> String {
        match request.argument.as_deref() {
            Some(argument) => format!("{detail}; argument sha256 {}", inspect::argument_sha256(argument)),
            None => detail,
        }
    }

    /// A call to a connection's tool was let through: the gateway may run it once. Called only after its record is written.
    fn grant(&self, request: &ApprovalRequest) {
        if connection_of(&request.tool).is_some() {
            if let Some(name) = request.tool.strip_prefix(SERVER_PREFIX) {
                self.grants.issue(&request.session_id, name);
            }
        }
    }

    fn write(&self, entry: NewEntry) -> Result<(), String> {
        let result = append_split(&self.audit_file, entry).map(|_| ());
        *self.audit_problem.lock().unwrap_or_else(|e| e.into_inner()) = result.as_ref().err().cloned();
        result
    }

    fn entry(&self, who: &str, what: &str, scope: String, decision: Option<Decision>, detail: String) -> NewEntry {
        NewEntry { at: (self.now)(), who: who.to_string(), what: what.to_string(), scope, decision: decision.map(|d| d.word().to_string()), detail: Some(detail) }
    }

    /// The owner allowed a connection's tool to an agent: that agent may use that connection from now on without the first-use ask.
    /// Recorded on the audit log first, and kept only if that worked. Neither failing stops the owner's answer, which is already
    /// recorded and is delivered: the cost is that the agent is asked again.
    fn keep_connection_use(&self, request: &ApprovalRequest, connection: &str) {
        let Some(record) = self.connection_use.read().unwrap_or_else(|e| e.into_inner()).clone() else { return };
        let entry = self.entry(
            "owner",
            "connection.use.approved",
            format!("session:{}", request.session_id),
            Some(Decision::Allow),
            format!("the agent of this session may use connection {connection} without being asked the first time; chosen on request {}", request.request_id),
        );
        if let Err(why) = self.write(entry) {
            log::error!("the first use of connection {connection} by session {} was not kept, because the audit log is unavailable: {why}", request.session_id);
            return;
        }
        if let Err(why) = record.approve(&request.session_id, connection) {
            log::error!("the first use of connection {connection} by session {} was not kept: {why}", request.session_id);
            let _ = self.write(self.entry("owner", "connection.use.approved.failed", format!("session:{}", request.session_id), None, format!("connection {connection} was approved by the owner but not kept: {why}")));
        }
    }

    fn new_rule_id(&self) -> String {
        let n = self.counter.fetch_add(1, Ordering::SeqCst);
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        format!("rule-{nanos:x}-{n}")
    }
}

impl ApprovalGate for Gate {
    fn on_request(&self, request: &ApprovalRequest) -> GateOutcome {
        let verdict = self.verdict(request);
        let by = verdict.why.text();
        let entry = self.entry(
            "gate",
            "approval.request",
            format!("session:{}", request.session_id),
            Some(verdict.decision),
            self.with_hash(request, format!("tool {}; request {}; decided by {by}", request.tool, request.request_id)),
        );
        let written = self.write(entry);
        match (verdict.decision, written) {
            // a deny refuses whether or not it could be recorded
            (Decision::Deny, written) => GateOutcome::Answer { allow: false, by, audit_unavailable: written.err() },
            (Decision::Allow, Ok(())) => {
                self.grant(request);
                GateOutcome::Answer { allow: true, by, audit_unavailable: None }
            }
            (Decision::Ask, Ok(())) => GateOutcome::AskOwner,
            // an allow or an ask that cannot be recorded is refused
            (_, Err(why)) => GateOutcome::Answer { allow: false, by: format!("refused, because the decision ({}) could not be recorded", verdict.decision.word()), audit_unavailable: Some(why) },
        }
    }

    fn record_owner_answer(&self, request: &ApprovalRequest, allow: bool) -> Result<(), String> {
        let decision = if allow { Decision::Allow } else { Decision::Deny };
        self.write(self.entry(
            "owner",
            "approval.answer",
            format!("session:{}", request.session_id),
            Some(decision),
            self.with_hash(request, format!("tool {}; request {}", request.tool, request.request_id)),
        ))?;
        if allow {
            self.remember(request);
            if let Some(connection) = connection_of(&request.tool) {
                self.keep_connection_use(request, connection);
            }
            self.grant(request);
        }
        Ok(())
    }

    fn recheck(&self, request: &ApprovalRequest) -> Recheck {
        let verdict = self.verdict(request);
        if verdict.decision != Decision::Deny {
            return Recheck::Allowed;
        }
        let why = verdict.why.text();
        // the refusal is recorded as a decision of the gate; one that cannot be recorded is still a refusal
        let _ = self.write(self.entry(
            "gate",
            "approval.answer.refused",
            format!("session:{}", request.session_id),
            Some(Decision::Deny),
            self.with_hash(request, format!("the owner's allow for tool {}; request {}; was refused because the gate now denies it: {why}", request.tool, request.request_id)),
        ));
        Recheck::Denied { why }
    }

    fn call_grants(&self) -> Option<Arc<CallGrants>> {
        Some(self.grants.clone())
    }

    fn attach_connection_use(&self, connection_use: Arc<dyn ConnectionUse>) {
        *self.connection_use.write().unwrap_or_else(|e| e.into_inner()) = Some(connection_use);
    }

    fn allows_file_edits(&self, session_id: &str) -> bool {
        self.bound_spec(session_id).is_some_and(|(_, spec)| spec.policy(policy::Capability::EditFiles) == Decision::Allow)
    }

    fn profile_word(&self, session_id: &str) -> Option<String> {
        self.bound_spec(session_id).map(|(name, _)| name.word().to_string())
    }

    fn bind_session_profile(&self, session_id: &str, profile: Option<&str>) {
        let mut bound = self.session_profiles.lock().unwrap_or_else(|e| e.into_inner());
        match profile {
            Some("reviewer") => {
                bound.insert(session_id.to_string(), ProfileName::Reviewer);
            }
            Some("builder") => {
                bound.insert(session_id.to_string(), ProfileName::Builder);
            }
            Some("research") => {
                bound.insert(session_id.to_string(), ProfileName::Research);
            }
            Some("custom") => {
                bound.insert(session_id.to_string(), ProfileName::Custom);
            }
            _ => {
                bound.remove(session_id);
            }
        }
    }

    fn bind_session_tool_rules(&self, session_id: &str, rules: &std::collections::BTreeMap<String, String>) {
        let mut session_rules = self.session_rules.lock().unwrap_or_else(|e| e.into_inner());
        session_rules.retain(|r| !matches!(&r.scope, Scope::Session(id) if id == session_id));
        for (tool, decision_str) in rules {
            let decision = match decision_str.as_str() {
                "allow" => Decision::Allow,
                "ask" => Decision::Ask,
                "deny" => Decision::Deny,
                _ => continue,
            };
            session_rules.push(Rule {
                id: self.new_rule_id(),
                scope: Scope::Session(session_id.to_string()),
                target: Target::Tool(tool.clone()),
                decision,
                set_at: (self.now)(),
                set_by: "agent".into(),
            });
        }
    }

    fn preview(&self, request: &ApprovalRequest) -> Preview {
        match self.verdict(request).decision {
            Decision::Allow => Preview::Allow,
            Decision::Ask => Preview::Ask,
            Decision::Deny => Preview::Deny,
        }
    }

    fn explain(&self, request: &ApprovalRequest) -> Option<String> {
        Some(self.verdict(request).why.text())
    }

    fn overview(&self) -> Option<serde_json::Value> {
        let loaded = load(&self.rules_file);
        let (profile, capabilities, unknown, mut rules, rules_problem) = match &loaded {
            Loaded::Unusable(why) => (None, Vec::new(), None, Vec::new(), Some(why.clone())),
            other => {
                let file = other.rules().expect("a usable file has rules");
                let spec = named_spec(file.profile, &file.custom);
                let rows: Vec<_> = spec.capabilities.iter().map(|(capability, decision)| serde_json::json!({ "capability": capability.word(), "decision": decision.word() })).collect();
                (Some(file.profile.word()), rows, Some(spec.unknown_tools.word()), file.rules.clone(), None)
            }
        };
        rules.extend(self.session_rules.lock().unwrap_or_else(|e| e.into_inner()).iter().filter(|r| r.set_by == "owner").cloned());
        let target = |t: &Target| match t {
            Target::Tool(name) => format!("tool {name}"),
            Target::Capability(c) => format!("capability {}", c.word()),
            Target::Connection(name) => format!("connection {name}"),
        };
        let rows: Vec<_> = rules.iter().map(|r| serde_json::json!({ "id": r.id, "target": target(&r.target), "decision": r.decision.word(), "scope": r.scope.word(), "set_at": r.set_at, "set_by": r.set_by })).collect();
        Some(serde_json::json!({ "profile": profile, "capabilities": capabilities, "unknown_tools": unknown, "rules": rows, "rules_problem": rules_problem, "audit_problem": self.status() }))
    }

    fn remove_allow_rule(&self, id: &str) -> Result<(), String> {
        let mut file = match load(&self.rules_file) {
            Loaded::Unusable(why) => return Err(format!("the rules file is unusable ({why}), so nothing was changed")),
            loaded => loaded.rules().expect("a usable file has rules").clone(),
        };
        let in_file = file.rules.iter().position(|r| r.id == id);
        let in_session = self.session_rules.lock().unwrap_or_else(|e| e.into_inner()).iter().position(|r| r.id == id && r.set_by == "owner");
        let rule = match (in_file, in_session) {
            (Some(at), _) => file.rules[at].clone(),
            (None, Some(at)) => self.session_rules.lock().unwrap_or_else(|e| e.into_inner())[at].clone(),
            (None, None) => return Err(format!("there is no rule {id}")),
        };
        if rule.decision != Decision::Allow {
            return Err(format!("rule {id} is a {} rule: only an allow rule can be removed here, because removing a {} rule would loosen the gate", rule.decision.word(), rule.decision.word()));
        }
        // recorded first: a removal that cannot be recorded is not made
        self.write(self.entry("owner", "policy.change", rule.scope.word(), None, format!("remove allow rule {}: {}", rule.id, rule.target_text())))
            .map_err(|why| format!("the audit log is unavailable ({why}), so nothing was changed"))?;
        match in_file {
            Some(at) => {
                file.rules.remove(at);
                save(&self.rules_file, &file)
            }
            None => {
                self.session_rules.lock().unwrap_or_else(|e| e.into_inner()).retain(|r| r.id != id);
                Ok(())
            }
        }
    }

    fn allow_always(&self, request: &ApprovalRequest, scope: AlwaysScope) -> Result<(), String> {
        let scope = match scope {
            AlwaysScope::Session => Scope::Session(request.session_id.clone()),
            AlwaysScope::Project => Scope::Project(request.cwd.clone()),
            AlwaysScope::User => Scope::User,
        };
        let rule = Rule { id: self.new_rule_id(), target: Target::Tool(request.tool.clone()), decision: Decision::Allow, scope: scope.clone(), set_at: (self.now)(), set_by: "owner".into() };
        // a file that cannot be read is never added to: the owner is told, and nothing is kept
        let persisted = match &scope {
            Scope::Session(_) => None,
            _ => match load(&self.rules_file) {
                Loaded::Unusable(why) => return Err(format!("the rules file is unusable ({why}), so nothing was kept")),
                loaded => Some(loaded.rules().expect("a usable file has rules").clone()),
            },
        };
        // recorded first: a rule that cannot be recorded is not kept
        self.write(self.entry(
            "owner",
            "policy.change",
            scope.word(),
            Some(Decision::Allow),
            format!("allow always: tool {}; rule {}; chosen on request {}", request.tool, rule.id, request.request_id),
        ))
        .map_err(|why| format!("the audit log is unavailable ({why}), so nothing was kept"))?;
        match persisted {
            None => self.session_rules.lock().unwrap_or_else(|e| e.into_inner()).push(rule),
            Some(mut rules) => {
                rules.rules.push(rule.clone());
                if let Err(why) = save(&self.rules_file, &rules) {
                    let _ = self.write(self.entry("owner", "policy.change.failed", scope.word(), None, format!("rule {} was recorded but not kept: {why}", rule.id)));
                    return Err(why);
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod shape_tests {
    use super::*;
    use crate::commands::audit_log::read_log;
    use policy::ProfileName;

    fn opened(profile: ProfileName) -> Gate {
        // The clock alone is not unique: on macOS two parallel tests can read the same instant and then share (and race over) one folder.
        static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("dream-cmd-gate-{}-{nanos}-{}", std::process::id(), NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        std::fs::create_dir_all(&dir).unwrap();
        let rules_path = dir.join("rules.json");
        let mut rules = store::Rules::default();
        rules.profile = profile;
        store::save(&rules_path, &rules).unwrap();
        Gate::with_files(rules_path, dir.join("audit.jsonl"), Arc::new(|| "2026-12-25T00:00:00Z".into()))
    }

    fn request(tool: &str, argument: &str) -> ApprovalRequest {
        ApprovalRequest { session_id: "s1".into(), cwd: "C:/work/app".into(), request_id: "r1".into(), tool: tool.into(), argument: Some(argument.into()) }
    }

    #[test]
    fn a_command_inside_the_folder_stays_an_ask_and_a_force_push_is_denied() {
        let gate = opened(ProfileName::Builder);
        assert_eq!(gate.verdict(&request("Bash", "git status")).decision, Decision::Ask);
        assert_eq!(gate.verdict(&request("Edit", "C:/work/app/src/main.rs")).decision, Decision::Allow);
        let pushed = request("Bash", "git push --force origin feature");
        assert_eq!(gate.verdict(&pushed).decision, Decision::Deny);
        gate.allow_always(&ApprovalRequest::named("s1", "C:/work/app", "r1", "Bash"), AlwaysScope::Session).unwrap();
        assert_eq!(gate.verdict(&pushed).decision, Decision::Deny, "an allow of Bash does not open a force push");
    }

    #[test]
    fn a_path_outside_the_folder_is_asked_once_for_the_session() {
        let gate = opened(ProfileName::Builder);
        let outside = request("Edit", "C:/other/secret.txt");
        assert_eq!(gate.verdict(&outside).decision, Decision::Ask);
        gate.record_owner_answer(&outside, true).unwrap();
        assert_eq!(gate.verdict(&outside).decision, Decision::Allow);
        assert_eq!(gate.verdict(&request("Bash", "git push origin main")).decision, Decision::Deny);
    }

    #[test]
    fn an_unknown_host_is_asked_once_and_a_registry_is_left_to_the_profile() {
        let gate = opened(ProfileName::Research);
        assert_eq!(gate.verdict(&request("WebFetch", "https://github.com/SeayInsights/dream-cmd")).decision, Decision::Allow);
        let other = request("WebFetch", "https://example.test/hook");
        assert_eq!(gate.verdict(&other).decision, Decision::Ask);
        gate.record_owner_answer(&other, true).unwrap();
        assert_eq!(gate.verdict(&other).decision, Decision::Allow);
    }

    #[test]
    fn the_audit_record_stores_the_hash_and_not_the_argument() {
        let gate = opened(ProfileName::Builder);
        let command = "git push --force origin feature";
        let outcome = gate.on_request(&request("Bash", command));
        assert!(matches!(outcome, GateOutcome::Answer { allow: false, .. }));
        let detail = read_log(&gate.audit_file, None).unwrap().records[0].record.detail.clone().unwrap();
        assert!(detail.contains("argument sha256 "));
        assert!(!detail.contains(command));
        assert!(!detail.contains("feature"));
    }
}
