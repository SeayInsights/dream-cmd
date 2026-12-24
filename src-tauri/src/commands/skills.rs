//! The webview's commands for the skills of a project. They are not agent commands: ADR 0021's seven stay as they are.
//! Each hands its fields to `AppSupervisor` and returns the library the file holds after the call.

use tauri::State;

use crate::agents::{SkillDraft, SkillLibrary, SkillLink};
use crate::app_supervisor::SessionError;
use crate::commands::sessions::{with_supervisor, SessionsState};

pub async fn list_in(state: &SessionsState, project: String) -> Result<SkillLibrary, SessionError> {
    with_supervisor(state, move |s| s.list_skills(&project)).await
}

pub async fn save_in(state: &SessionsState, project: String, skills: Vec<SkillDraft>, equipped: Vec<SkillLink>) -> Result<SkillLibrary, SessionError> {
    with_supervisor(state, move |s| s.save_skills(&project, skills, equipped)).await
}

#[tauri::command]
pub async fn skill_list(state: State<'_, SessionsState>, project: String) -> Result<SkillLibrary, SessionError> {
    list_in(&state, project).await
}

#[tauri::command]
pub async fn skill_save(state: State<'_, SessionsState>, project: String, skills: Vec<SkillDraft>, equipped: Vec<SkillLink>) -> Result<SkillLibrary, SessionError> {
    save_in(&state, project, skills, equipped).await
}
