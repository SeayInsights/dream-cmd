//! The webview's commands for the hand-offs of a project (work order b11768fb, ADR 0022). Read only: the window can list a
//! project's hand-offs and read one, and it cannot send, answer or fail one: that is the agents' (through the tools) and Dream Command's
//! (delivery). Each command is one call to a `*_in` function that takes the state and does the work, so that a test can run the work without a window.

use tauri::State;

use crate::app_supervisor::SessionError;
use crate::commands::sessions::{with_supervisor, SessionsState};
use crate::handoffs::Handoff;

pub async fn list_in(state: &SessionsState, project: String) -> Result<Vec<Handoff>, SessionError> {
    with_supervisor(state, move |s| s.handoffs(&project)).await
}

pub async fn read_in(state: &SessionsState, id: String) -> Result<Handoff, SessionError> {
    with_supervisor(state, move |s| s.handoff(&id)).await
}

/// The hand-offs of the project in `project`, newest first.
#[tauri::command]
pub async fn handoff_list(state: State<'_, SessionsState>, project: String) -> Result<Vec<Handoff>, SessionError> {
    list_in(&state, project).await
}

/// One hand-off, its task and its reply in full.
#[tauri::command]
pub async fn handoff_read(state: State<'_, SessionsState>, id: String) -> Result<Handoff, SessionError> {
    read_in(&state, id).await
}
