//! The terminal commands the webview can call.
//!
//! What they give a script running in the webview: a shell, running as the user. It can open up to 16 of
//! them (in the user's home or any directory it names), type anything into them, and close them, so any
//! script in the webview has the user's full authority on this machine. A terminal is that by nature; the
//! Tauri capability (`permissions: []`) does not and cannot limit it, because these commands are the app's
//! //! own. What the commands do not do is take a program, a command line, arguments or an environment from the
//! webview: only the shell the app picks can be started (`pwsh.exe` if it is on the PATH, else `powershell.exe`,
//! on Windows; `$SHELL` if it is an absolute path to a file, else `/bin/sh`, elsewhere), so there is no second way
//! in beside the shell itself.
//! The webview's own content is therefore the boundary to keep clean: nothing remote and no untrusted
//! HTML may be rendered in it.
//!
//! Output travels over a channel passed to `pty_spawn`: raw bytes for program output and one JSON
//! message, `{"exit": code}`, when the program ends (`null` when it has no code, e.g. it was killed by a
//! signal). A channel needs no webview permission.
//!
//! A terminal belongs to the webview that opened it. When that webview starts a new page (a reload) or its
//! window closes, its terminals are ended: the page has lost the channel and the ids, so nothing could ever
//! write to or close them again.

use std::path::PathBuf;
use std::sync::Arc;

use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::{State, Webview};

use super::session::{default_shell_spec, PtyEvent, PtyManager, Sink};

/// The managed state holding every open terminal.
pub struct PtyState(pub PtyManager);

fn channel_sink(channel: Channel<InvokeResponseBody>) -> Sink {
    Arc::new(move |event| {
        let message = match event {
            PtyEvent::Output(bytes) => InvokeResponseBody::Raw(bytes),
            PtyEvent::Exit { code } => InvokeResponseBody::Json(serde_json::json!({ "exit": code }).to_string()),
        };
        // A send to a page that is gone is dropped; `kill_owned_by` ends that page's sessions as it starts a
        // new one or closes, so a session does not outlive its page.
        let _ = channel.send(message);
    })
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from).filter(|p| p.is_dir())
}

#[tauri::command]
pub fn pty_spawn(
    state: State<'_, PtyState>,
    webview: Webview,
    cwd: Option<String>,
    rows: u16,
    cols: u16,
    on_event: Channel<InvokeResponseBody>,
) -> Result<u32, String> {
    let dir = match cwd {
        Some(path) => Some(PathBuf::from(path)),
        None => home_dir(),
    };
    state
        .0
        .spawn_owned(webview.label(), default_shell_spec(dir, rows, cols), channel_sink(on_event))
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn pty_write(state: State<'_, PtyState>, id: u32, data: String) -> Result<(), String> {
    state.0.write(id, data.as_bytes()).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn pty_resize(state: State<'_, PtyState>, id: u32, rows: u16, cols: u16) -> Result<(), String> {
    state.0.resize(id, rows, cols).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn pty_ack(state: State<'_, PtyState>, id: u32, bytes: u32) -> Result<(), String> {
    state.0.ack(id, bytes as usize).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn pty_kill(state: State<'_, PtyState>, id: u32) -> Result<(), String> {
    state.0.kill(id).map_err(|e| e.to_string())
}
