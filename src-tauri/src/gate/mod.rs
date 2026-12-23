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
//! What the audit record holds: the tool's name, the request's id, who decided and why. Never the tool's input: v1 does not
//! receive it (the backend's request carries only the tool's name), so there is nothing to redact, and matching on a path or a
//! command line is not done.

pub mod policy;
pub mod store;

use std::collections::HashMap;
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
        }
    }

    /// Why the audit log is unavailable, or None when the last write worked. Nothing reads it yet: no screen shows the gate's
    /// state, although the shipped app creates the gate (`app_supervisor`). An interface that says the audit log is unavailable would say it from this, or
    /// from the `audit_unavailable` field of the supervisor's `approval_decided` event.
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
                decide(name, &spec, &all, &as_request)
            }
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
            format!("tool {}; request {}; decided by {by}", request.tool, request.request_id),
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
            format!("tool {}; request {}", request.tool, request.request_id),
        ))?;
        if allow {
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
            format!("the owner's allow for tool {}; request {}; was refused because the gate now denies it: {why}", request.tool, request.request_id),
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

    fn preview(&self, request: &ApprovalRequest) -> Preview {
        match self.verdict(request).decision {
            Decision::Allow => Preview::Allow,
            Decision::Ask => Preview::Ask,
            Decision::Deny => Preview::Deny,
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
