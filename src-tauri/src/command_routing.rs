//! A pure decision about where a command would go. The caller supplies the project's agents and
//! the backends registered by the session supervisor; this module keeps no parallel roster and
//! never starts a process. Dispatch uses the decision only after the owner confirms the target.

use std::collections::BTreeSet;

use crate::agents::Agent;

pub struct RouteContext<'a> {
    pub project: &'a str,
    pub backends: &'a [String],
    pub agents: &'a [Agent],
}

#[derive(Default)]
pub struct RouteSelection<'a> {
    pub backend: Option<&'a str>,
    pub agent_id: Option<&'a str>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum RouteSource {
    Agent,
    Backend,
    OnlyBackend,
}

#[derive(Debug, PartialEq, Eq)]
pub struct RouteDecision {
    pub project: String,
    pub backend: String,
    pub agent_id: Option<String>,
    pub prompt: String,
    pub source: RouteSource,
}

#[derive(Debug, PartialEq, Eq)]
pub enum RouteError {
    EmptyCommand,
    NoProject,
    NoBackends,
    AmbiguousBackends(Vec<String>),
    BackendUnavailable {
        requested: String,
        available: Vec<String>,
    },
    BackendConflict {
        selected: String,
        agent_backend: String,
    },
    AgentUnavailable(String),
}

/// Select an explicit agent or backend, or the sole available backend. Multiple possible backends
/// require an owner choice; command text is not used to guess a provider or change the prompt.
pub fn decide_route(
    text: &str,
    selection: RouteSelection<'_>,
    context: &RouteContext<'_>,
) -> Result<RouteDecision, RouteError> {
    if text.trim().is_empty() {
        return Err(RouteError::EmptyCommand);
    }
    if context.project.trim().is_empty() {
        return Err(RouteError::NoProject);
    }

    let available: Vec<String> = context
        .backends
        .iter()
        .map(String::as_str)
        .collect::<BTreeSet<_>>()
        .into_iter()
        .map(str::to_string)
        .collect();
    let agent = match selection.agent_id {
        Some(id) => Some(
            context
                .agents
                .iter()
                .find(|agent| agent.id == id && agent.project == context.project)
                .ok_or_else(|| RouteError::AgentUnavailable(id.to_string()))?,
        ),
        None => None,
    };

    let (backend, source) = if let Some(agent) = agent {
        if let Some(selected) = selection.backend {
            if selected != agent.backend {
                return Err(RouteError::BackendConflict {
                    selected: selected.to_string(),
                    agent_backend: agent.backend.clone(),
                });
            }
        }
        (agent.backend.as_str(), RouteSource::Agent)
    } else if let Some(selected) = selection.backend {
        (selected, RouteSource::Backend)
    } else {
        match available.as_slice() {
            [] => return Err(RouteError::NoBackends),
            [only] => (only.as_str(), RouteSource::OnlyBackend),
            _ => return Err(RouteError::AmbiguousBackends(available)),
        }
    };
    if !available.iter().any(|name| name == backend) {
        return Err(RouteError::BackendUnavailable {
            requested: backend.to_string(),
            available,
        });
    }

    Ok(RouteDecision {
        project: context.project.to_string(),
        backend: backend.to_string(),
        agent_id: agent.map(|agent| agent.id.clone()),
        prompt: text.to_string(),
        source,
    })
}
