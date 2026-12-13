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

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use crate::commands::audit_log::{append_split, log_path, now_rfc3339, NewEntry};
use crate::supervisor::approval::{ApprovalGate, ApprovalRequest, GateOutcome, Recheck};
use crate::supervisor::protocol::AlwaysScope;

use policy::{decide, Decision, Request, Rule, Scope, Target, Verdict, Why};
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
}

impl Gate {
    /// A gate whose files are in the app's data directory (`gate/rules.json` and `audit/audit.jsonl`).
    pub fn new(app_data_dir: &Path) -> Gate {
        Gate::with_files(rules_path(app_data_dir), log_path(app_data_dir), Arc::new(now_rfc3339))
    }

    pub fn with_files(rules_file: PathBuf, audit_file: PathBuf, now: TimeSource) -> Gate {
        Gate { rules_file, audit_file, now, session_rules: Mutex::new(Vec::new()), audit_problem: Mutex::new(None), counter: AtomicU64::new(0) }
    }

    /// Why the audit log is unavailable, or None when the last write worked. Nothing reads it yet: no screen shows the gate's
    /// state, although the shipped app creates the gate (`app_supervisor`). An interface that says the audit log is unavailable would say it from this, or
    /// from the `audit_unavailable` field of the supervisor's `approval_decided` event.
    pub fn status(&self) -> Option<String> {
        self.audit_problem.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// The decision for a request, from the rules file as it is now and the session rules. Fails closed.
    pub fn verdict(&self, request: &ApprovalRequest) -> Verdict {
        let as_request = Request { session_id: &request.session_id, cwd: &request.cwd, tool: &request.tool };
        match load(&self.rules_file) {
            Loaded::Unusable(reason) => Verdict { decision: Decision::Deny, why: Why::RulesUnreadable(reason) },
            loaded => {
                let rules = loaded.rules().expect("a usable file has rules");
                let mut all = rules.rules.clone();
                all.extend(self.session_rules.lock().unwrap_or_else(|e| e.into_inner()).iter().cloned());
                decide(rules.profile, &rules.profile_spec(), &all, &as_request)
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
            (Decision::Allow, Ok(())) => GateOutcome::Answer { allow: true, by, audit_unavailable: None },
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
        ))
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
