//! The webview's commands for the agents of a project (work order b50b027b, ADR 0021). Each is one function of `AppSupervisor`, run
//! off the window's thread like the session commands, and nothing more: a command takes the fields of an agent and an id, never a
//! supervisor request as text. They share `SessionsState` with the session commands, so the app still opens when the supervisor
//! cannot, and every command then says why.
//!
//! Each command hands what it was given, as it is, to a `*_in` function that takes the state and does the work, so that a test can run
//! the work without a window (a mock app cannot run in the tests on Windows, as `session_watch`'s `watch_into` is also tested).

use tauri::State;

use crate::agents::Agent;
use crate::app_supervisor::{SessionError, StartedSession};
use crate::commands::sessions::{with_supervisor, SessionsState};

pub async fn list_in(state: &SessionsState, project: String) -> Result<Vec<Agent>, SessionError> {
    with_supervisor(state, move |s| s.list_agents(&project)).await
}

pub async fn backends_in(state: &SessionsState) -> Result<Vec<String>, SessionError> {
    with_supervisor(state, |s| Ok(s.agent_backends())).await
}

type ToolRules = std::collections::BTreeMap<String, String>;

pub async fn create_in(state: &SessionsState, project: String, name: String, backend: String, model: Option<String>, role: String, profile: Option<String>, tool_rules: Option<ToolRules>) -> Result<Agent, SessionError> {
    with_supervisor(state, move |s| {
        let agent = s.create_agent_with_profile(&project, &name, &backend, model.as_deref(), &role, profile.as_deref())?;
        with_rules(s, agent, tool_rules)
    }).await
}

pub async fn update_in(state: &SessionsState, id: String, name: String, backend: String, model: Option<String>, role: String, profile: Option<String>, tool_rules: Option<ToolRules>) -> Result<Agent, SessionError> {
    with_supervisor(state, move |s| {
        let agent = s.update_agent_with_profile(&id, &name, &backend, model.as_deref(), &role, profile.as_deref())?;
        with_rules(s, agent, tool_rules)
    }).await
}

/// The agent as saved, with its per-tool rules set when the window sent some.
fn with_rules(s: &crate::app_supervisor::AppSupervisor, agent: Agent, rules: Option<ToolRules>) -> Result<Agent, SessionError> {
    match rules {
        Some(rules) => s.set_agent_tool_rules(&agent.id, rules),
        None => Ok(agent),
    }
}

pub async fn models_in(state: &SessionsState, backend: String) -> Result<Vec<String>, SessionError> {
    with_supervisor(state, move |s| Ok(s.agent_models(&backend))).await
}

pub async fn signed_in_in(state: &SessionsState, backend: String) -> Result<Option<bool>, SessionError> {
    with_supervisor(state, move |s| Ok(s.agent_signed_in(&backend))).await
}

pub async fn set_orchestrator_in(state: &SessionsState, id: String, orchestrator: Option<String>) -> Result<Agent, SessionError> {
    with_supervisor(state, move |s| s.set_agent_orchestrator(&id, orchestrator.as_deref())).await
}

pub async fn remove_in(state: &SessionsState, id: String) -> Result<(), SessionError> {
    with_supervisor(state, move |s| s.remove_agent(&id)).await
}

pub async fn start_in(state: &SessionsState, id: String) -> Result<StartedSession, SessionError> {
    with_supervisor(state, move |s| s.start_agent(&id)).await
}

#[tauri::command]
pub async fn agent_list(state: State<'_, SessionsState>, project: String) -> Result<Vec<Agent>, SessionError> {
    list_in(&state, project).await
}

/// The backends an agent can be started on, by name.
#[tauri::command]
pub async fn agent_backends(state: State<'_, SessionsState>) -> Result<Vec<String>, SessionError> {
    backends_in(&state).await
}

#[tauri::command]
pub async fn agent_create(state: State<'_, SessionsState>, project: String, name: String, backend: String, model: Option<String>, role: String, profile: Option<String>, tool_rules: Option<std::collections::BTreeMap<String, String>>) -> Result<Agent, SessionError> {
    create_in(&state, project, name, backend, model, role, profile, tool_rules).await
}

#[tauri::command]
pub async fn agent_update(state: State<'_, SessionsState>, id: String, name: String, backend: String, model: Option<String>, role: String, profile: Option<String>, tool_rules: Option<std::collections::BTreeMap<String, String>>) -> Result<Agent, SessionError> {
    update_in(&state, id, name, backend, model, role, profile, tool_rules).await
}

/// Model ids for one backend. Grok reads `grok models` and falls back to a known list. Other backends return nothing.
#[tauri::command]
pub async fn agent_models(state: State<'_, SessionsState>, backend: String) -> Result<Vec<String>, SessionError> {
    models_in(&state, backend).await
}

/// `Some(true)` when Grok's `grok models` says the CLI is signed in. `Some(false)` when it does not.
/// `None` for every other backend. The probe stores no token.
#[tauri::command]
pub async fn agent_signed_in(state: State<'_, SessionsState>, backend: String) -> Result<Option<bool>, SessionError> {
    signed_in_in(&state, backend).await
}

#[tauri::command]
pub async fn agent_set_orchestrator(state: State<'_, SessionsState>, id: String, orchestrator: Option<String>) -> Result<Agent, SessionError> {
    set_orchestrator_in(&state, id, orchestrator).await
}

#[tauri::command]
pub async fn agent_remove(state: State<'_, SessionsState>, id: String) -> Result<(), SessionError> {
    remove_in(&state, id).await
}

/// Starts a session as the agent: in its folder, on its backend and model. The window shows it in the Sessions panel.
#[tauri::command]
pub async fn agent_start(state: State<'_, SessionsState>, id: String) -> Result<StartedSession, SessionError> {
    start_in(&state, id).await
}
