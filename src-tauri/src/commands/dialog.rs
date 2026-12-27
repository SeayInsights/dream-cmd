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
