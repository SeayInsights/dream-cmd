//! What the Gate page and the approval card may ask of the gate. Read-only, except that an ALLOW rule can be taken away
//! (`gate_rule_remove`): that only tightens the gate, it is recorded first, and a deny or ask rule is refused. Nothing here
//! creates a rule or grants an "allow always" (ADR 0019 decision 13).

use tauri::State;

use crate::app_supervisor::SessionError;
use crate::commands::sessions::{with_supervisor, SessionsState};

/// The rules in force and whether the gate can record, for the Gate page.
#[tauri::command]
pub async fn gate_overview(state: State<'_, SessionsState>) -> Result<serde_json::Value, SessionError> {
    with_supervisor(&state, |s| s.gate_overview()).await
}

/// Takes one allow rule away. A deny or ask rule is refused.
#[tauri::command]
pub async fn gate_rule_remove(state: State<'_, SessionsState>, rule_id: String) -> Result<(), SessionError> {
    with_supervisor(&state, move |s| s.gate_remove_allow_rule(&rule_id)).await
}

/// Why the gate asked about the approval a session waits on, in the gate's words. Never the command.
#[tauri::command]
pub async fn approval_why(state: State<'_, SessionsState>, session_id: String, request_id: String) -> Result<String, SessionError> {
    with_supervisor(&state, move |s| s.approval_why(&session_id, &request_id)).await
}
