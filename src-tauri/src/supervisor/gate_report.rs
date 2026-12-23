//! One turn's gate decisions, copied to Dream Studio beside the turn.
//!
//! The hash-chained audit log remains the record that can refuse an allow or an ask.
//! This copy is counts and the shape of each decision: the tool's name, the capability
//! that name belongs to, the decision, and whether a person confirmed it. The tool's
//! input is not here. The gate does not receive it.

use serde::Serialize;

use crate::gate::policy::capability_of;

/// What one decision was, without the tool's input.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GateDecision {
    pub tool: String,
    /// The capability the tool belongs to (`run_commands`, `edit_files`, …), or `unknown`.
    pub argument_shape: String,
    pub decision: String,
    pub owner_confirmed: bool,
}

/// What the supervisor asks Dream Studio to keep for one turn that had decisions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GateReport {
    pub session_id: String,
    pub cwd: String,
    pub project_id: Option<String>,
    pub profile: Option<String>,
    pub decisions: Vec<GateDecision>,
}

pub trait GateReporter: Send + Sync {
    fn report(&self, report: &GateReport);
}

/// Arguments after `ds` for one turn's decisions. `token` is the write's own token.
pub fn record_arguments(report: &GateReport, token: &str) -> Vec<String> {
    let decisions = serde_json::to_string(&report.decisions).unwrap_or_else(|_| "[]".to_string());
    let mut args = vec![
        "gate".into(),
        "record".into(),
        "--session".into(),
        report.session_id.clone(),
        "--report-token".into(),
        token.to_string(),
        "--decisions".into(),
        decisions,
    ];
    if let Some(profile) = &report.profile {
        args.push("--profile".into());
        args.push(profile.clone());
    }
    if let Some(project) = &report.project_id {
        args.push("--project".into());
        args.push(project.clone());
    }
    args
}

/// One decision from the tool the session was waiting on. The shape is the capability, not the input.
pub fn decision(tool: &str, allow: bool, owner_confirmed: bool) -> GateDecision {
    GateDecision {
        tool: tool.to_string(),
        argument_shape: argument_shape(tool),
        decision: if allow { "allow" } else { "deny" }.to_string(),
        owner_confirmed,
    }
}

/// The capability word for a tool. A tool the gate does not know is `unknown`, not its input.
pub fn argument_shape(tool: &str) -> String {
    capability_of(tool).map(|capability| capability.word().to_string()).unwrap_or_else(|| "unknown".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_record_names_the_tool_and_its_capability_and_not_the_input() {
        let report = GateReport {
            session_id: "s1".into(),
            cwd: "C:/work".into(),
            project_id: Some("p1".into()),
            profile: Some("builder".into()),
            decisions: vec![GateDecision {
                tool: "Bash".into(),
                argument_shape: argument_shape("Bash"),
                decision: "deny".into(),
                owner_confirmed: false,
            }],
        };
        let args = record_arguments(&report, "dc-token");
        let decisions = args.iter().position(|arg| arg == "--decisions").map(|index| args[index + 1].as_str()).unwrap();
        assert_eq!(decisions, r#"[{"tool":"Bash","argument_shape":"run_commands","decision":"deny","owner_confirmed":false}]"#);
        assert!(!decisions.contains("git status"), "the tool's input is not the shape");
        assert!(args.windows(2).any(|pair| pair[0] == "--profile" && pair[1] == "builder"));
        assert!(args.windows(2).any(|pair| pair[0] == "--project" && pair[1] == "p1"));
        assert_eq!(argument_shape("NotATool"), "unknown");
    }
}
