use std::path::PathBuf;

/// Asks the owner for a folder with the system's own dialog and returns the path, or None if they closed it.
/// The window needs no permission for this: the dialog is opened here, and only the chosen path goes back.
#[tauri::command]
pub async fn pick_folder(start: Option<String>) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut dialog = rfd::FileDialog::new().set_title("Choose a folder");
        if let Some(dir) = start.map(|s| PathBuf::from(s.trim())).filter(|p| p.is_dir()) {
            dialog = dialog.set_directory(dir);
        }
        dialog.pick_folder().map(|path| path.to_string_lossy().into_owned())
    })
    .await
    .map_err(|e| e.to_string())
}

fn clip(text: String, at: usize) -> String {
    if text.chars().count() <= at { text } else { text.chars().take(at).collect::<String>() + "…" }
}

/// Tells the owner something needs them: an operating system notification and a flash of the taskbar button.
/// Only while the window is not in front: someone looking at the app is told by the app, and a toast over it is noise.
/// The window has no permission for the notification plugin, so this command is the only way a page can show one,
/// and it shows only the text it is given.
#[tauri::command]
pub fn notify_owner(app: tauri::AppHandle, window: tauri::WebviewWindow, title: String, body: String) -> Result<(), String> {
    use tauri_plugin_notification::NotificationExt;
    if window.is_focused().unwrap_or(false) {
        return Ok(());
    }
    app.notification()
        .builder()
        .title(clip(title, 80))
        .body(clip(body, 200))
        .show()
        .map_err(|e| e.to_string())?;
    let _ = window.request_user_attention(Some(tauri::UserAttentionType::Informational));
    Ok(())
}
