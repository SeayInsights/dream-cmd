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

/// Whether a file in the editor has unsaved text, as the window last said, and whether the owner is being asked about it now.
/// The webview's own "leave this page?" question does not stop a desktop window from closing, so the close is held here.
#[derive(Default)]
pub struct UnsavedWork {
    unsaved: std::sync::atomic::AtomicBool,
    asking: std::sync::atomic::AtomicBool,
}

/// What a request to close the window does.
#[derive(Debug, PartialEq, Eq)]
pub enum CloseDecision {
    /// Nothing is unsaved: close.
    Close,
    /// Something is unsaved and nobody has been asked: hold the close and ask.
    Ask,
    /// Something is unsaved and a question is already open: hold the close and ask nothing more.
    Hold,
}

impl UnsavedWork {
    pub fn decide(&self) -> CloseDecision {
        use std::sync::atomic::Ordering::SeqCst;
        if !self.unsaved.load(SeqCst) {
            CloseDecision::Close
        } else if self.asking.compare_exchange(false, true, SeqCst, SeqCst).is_ok() {
            CloseDecision::Ask
        } else {
            CloseDecision::Hold
        }
    }
    pub fn set(&self, unsaved: bool) {
        self.unsaved.store(unsaved, std::sync::atomic::Ordering::SeqCst);
    }
    /// The owner answered: `leave` true lets the next close go through.
    pub fn answered(&self, leave: bool) {
        if leave {
            self.set(false);
        }
        self.asking.store(false, std::sync::atomic::Ordering::SeqCst);
    }
}

/// The window says whether any open file has unsaved text. Only a yes or a no, nothing about the files.
#[tauri::command]
pub fn set_unsaved_work(state: tauri::State<UnsavedWork>, unsaved: bool) {
    state.set(unsaved);
}

/// Holds a request to close the window while a file has unsaved text and asks the owner, in the system's own dialog, whether to
/// close anyway. Runs on its own thread: the dialog waits for an answer.
pub fn guard_close(window: &tauri::Window, api: &tauri::CloseRequestApi) {
    use tauri::Manager;
    let state = window.state::<UnsavedWork>();
    match state.decide() {
        CloseDecision::Close => {}
        CloseDecision::Hold => api.prevent_close(),
        CloseDecision::Ask => {
            api.prevent_close();
            let window = window.clone();
            std::thread::spawn(move || {
                let leave = rfd::MessageDialog::new()
                    .set_title("Unsaved changes")
                    .set_description("Some open files have unsaved changes. Close Dream Command and lose them?")
                    .set_level(rfd::MessageLevel::Warning)
                    .set_buttons(rfd::MessageButtons::YesNo)
                    .show()
                    == rfd::MessageDialogResult::Yes;
                window.state::<UnsavedWork>().answered(leave);
                if leave {
                    let _ = window.close();
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_close_goes_through_when_nothing_is_unsaved_is_held_and_asked_once_when_something_is() {
        let work = UnsavedWork::default();
        assert_eq!(work.decide(), CloseDecision::Close);
        work.set(true);
        assert_eq!(work.decide(), CloseDecision::Ask);
        assert_eq!(work.decide(), CloseDecision::Hold, "a second close while the question is open does not ask again");
        work.answered(false);
        assert_eq!(work.decide(), CloseDecision::Ask, "the owner kept editing, so the next close asks again");
        work.answered(true);
        assert_eq!(work.decide(), CloseDecision::Close, "the owner chose to leave");
    }
}
