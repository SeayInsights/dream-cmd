//! Account profiles: a split of CLI logins and keychain entries on this computer.
//! These commands are not agent commands. A gate profile is still the word on an agent.

use crate::commands::connections::CommandError;
use crate::profiles::{self, ProfileList, ProfileView, SignInReport, ToolStatus};

fn failed(message: String) -> CommandError {
    let code = if message.contains("not installed") || message.contains("not available") { "unavailable" } else { "invalid" };
    CommandError::new(code, message)
}

async fn run<T: Send + 'static>(work: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, CommandError> {
    tauri::async_runtime::spawn_blocking(work).await.map_err(|e| CommandError::new("unavailable", format!("the work did not finish: {e}")))?.map_err(failed)
}

#[tauri::command]
pub async fn profile_list() -> Result<ProfileList, CommandError> {
    run(profiles::list).await
}

#[tauri::command]
pub async fn profile_create(name: String) -> Result<ProfileView, CommandError> {
    run(move || profiles::create(&name)).await
}

#[tauri::command]
pub async fn profile_select(id: String) -> Result<(), CommandError> {
    run(move || profiles::select(&id)).await
}

#[tauri::command]
pub async fn profile_github_status() -> Result<ToolStatus, CommandError> {
    run(profiles::github_status).await
}

#[tauri::command]
pub async fn profile_tool_status(tool: String) -> Result<SignInReport, CommandError> {
    run(move || profiles::tool_status(&tool)).await
}

#[tauri::command]
pub async fn profile_sign_in(tool: String) -> Result<SignInReport, CommandError> {
    run(move || profiles::sign_in(&tool)).await
}

#[tauri::command]
pub async fn profile_sign_in_read(tool: String) -> Result<SignInReport, CommandError> {
    run(move || profiles::sign_in_read(&tool)).await
}
