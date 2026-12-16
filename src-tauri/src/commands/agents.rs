//! The webview's commands for the agents of a project (work order b50b027b, ADR 0021). Each is one function of `AppSupervisor`, run
//! off the window's thread like the session commands, and nothing more: a command takes the fields of an agent and an id, never a
//! supervisor request as text. They share `SessionsState` with the session commands, so the app still opens when the supervisor
//! cannot, and every command then says why.

use tauri::State;

use crate::agents::Agent;
use crate::app_supervisor::{SessionError, StartedSession};
use crate::commands::sessions::{with_supervisor, SessionsState};

#[tauri::command]
pub async fn agent_list(state: State<'_, SessionsState>, project: String) -> Result<Vec<Agent>, SessionError> {
    with_supervisor(&state, move |s| s.list_agents(&project)).await
}

/// The backends an agent can be started on, by name.
#[tauri::command]
pub async fn agent_backends(state: State<'_, SessionsState>) -> Result<Vec<String>, SessionError> {
    with_supervisor(&state, |s| Ok(s.agent_backends())).await
}

#[tauri::command]
pub async fn agent_create(state: State<'_, SessionsState>, project: String, name: String, backend: String, model: Option<String>, role: String) -> Result<Agent, SessionError> {
    with_supervisor(&state, move |s| s.create_agent(&project, &name, &backend, model.as_deref(), &role)).await
}

#[tauri::command]
pub async fn agent_update(state: State<'_, SessionsState>, id: String, name: String, backend: String, model: Option<String>, role: String) -> Result<Agent, SessionError> {
    with_supervisor(&state, move |s| s.update_agent(&id, &name, &backend, model.as_deref(), &role)).await
}

#[tauri::command]
pub async fn agent_set_orchestrator(state: State<'_, SessionsState>, id: String, orchestrator: Option<String>) -> Result<Agent, SessionError> {
    with_supervisor(&state, move |s| s.set_agent_orchestrator(&id, orchestrator.as_deref())).await
}

#[tauri::command]
pub async fn agent_remove(state: State<'_, SessionsState>, id: String) -> Result<(), SessionError> {
    with_supervisor(&state, move |s| s.remove_agent(&id)).await
}

/// Starts a session as the agent: in its folder, on its backend and model. The window shows it in the Sessions panel.
#[tauri::command]
pub async fn agent_start(state: State<'_, SessionsState>, id: String) -> Result<StartedSession, SessionError> {
    with_supervisor(&state, move |s| s.start_agent(&id)).await
}
