//! The terminal commands the webview can call. They are deliberately narrow: the webview can open a
//! terminal running the user's default shell in a directory at a size, write what the user types, resize
//! it, acknowledge output it has taken, and close it. It cannot name a program, a command line,
//! arguments or environment, so these commands are not a way to run anything else.
//!
//! Output travels over a channel passed to `pty_spawn`: raw bytes for program output and one JSON
//! message, `{"exit": code}`, when the program ends. A channel needs no webview permission.

use std::path::PathBuf;
use std::sync::Arc;

use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::State;

use super::session::{default_shell_spec, PtyEvent, PtyManager, Sink};

/// The managed state holding every open terminal.
pub struct PtyState(pub PtyManager);

fn channel_sink(channel: Channel<InvokeResponseBody>) -> Sink {
    Arc::new(move |event| {
        let message = match event {
            PtyEvent::Output(bytes) => InvokeResponseBody::Raw(bytes),
            PtyEvent::Exit { code } => InvokeResponseBody::Json(serde_json::json!({ "exit": code }).to_string()),
        };
        // The webview may be gone (a reload or a closed window); the session is then ended by its owner.
        let _ = channel.send(message);
    })
}

fn home_dir() -> Option<PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from).filter(|p| p.is_dir())
}

#[tauri::command]
pub fn pty_spawn(
    state: State<'_, PtyState>,
    cwd: Option<String>,
    rows: u16,
    cols: u16,
    on_event: Channel<InvokeResponseBody>,
) -> Result<u32, String> {
    let dir = match cwd {
        Some(path) => Some(PathBuf::from(path)),
        None => home_dir(),
    };
    state.0.spawn(default_shell_spec(dir, rows, cols), channel_sink(on_event)).map_err(|e| e.to_string())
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
