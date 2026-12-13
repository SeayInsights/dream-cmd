//! The webview's commands for agent sessions (work order 2e5a9944). Each is one function of `AppSupervisor`, run off the
//! window's thread (a message waits for the backend, which may take a while to start), and nothing more: no command here takes
//! a supervisor request as text and none grants an "allow always" (see `app_supervisor`).
//!
//! `SessionsState` holds the supervisor, or the reason there is none. The app still opens when the sessions log cannot, and
//! every command then says why, instead of the app failing to start or a command failing with nothing said.

use std::sync::{Arc, OnceLock};

use tauri::{AppHandle, Emitter, Manager, State};

use crate::app_supervisor::{AppSupervisor, Forwarder, SessionError, StartedSession};
use crate::supervisor::protocol::{Event, SessionSummary};

/// The name of the event that carries every session event to the webview.
pub const EVENT_NAME: &str = "supervisor-event";

pub struct SessionsState {
    supervisor: OnceLock<Result<Arc<AppSupervisor>, SessionError>>,
    forwarder: std::sync::Mutex<Option<Forwarder>>,
}

impl SessionsState {
    pub fn new() -> SessionsState {
        SessionsState { supervisor: OnceLock::new(), forwarder: std::sync::Mutex::new(None) }
    }

    /// Builds the supervisor from the app's data directory, and starts handing its events to the webview. Called once, at start.
    pub fn start(&self, app: &AppHandle) {
        let opened = match app.path().app_data_dir() {
            Ok(dir) => AppSupervisor::open_in_app(&dir).map(Arc::new),
            Err(e) => Err(SessionError::new("log_unavailable", format!("the app's data directory is not known: {e}"))),
        };
        if let Ok(supervisor) = &opened {
            for (session, why) in supervisor.damaged() {
                log::warn!("session {session} is set aside: {why}");
            }
            let handle = app.clone();
            let forwarder = supervisor.forward_events(move |event| {
                if let Err(e) = handle.emit(EVENT_NAME, &event) {
                    log::warn!("a session event could not be sent to the window: {e}");
                }
            });
            *self.forwarder.lock().unwrap_or_else(|e| e.into_inner()) = Some(forwarder);
        } else if let Err(why) = &opened {
            log::error!("sessions are unavailable: {why}");
        }
        let _ = self.supervisor.set(opened);
    }

    /// Ends every session's process and the thread that hands events to the window. Called when the window is destroyed.
    pub fn stop(&self) {
        if let Some(Ok(supervisor)) = self.supervisor.get() {
            supervisor.shutdown();
        }
        if let Some(mut forwarder) = self.forwarder.lock().unwrap_or_else(|e| e.into_inner()).take() {
            forwarder.stop();
        }
    }

    pub fn get(&self) -> Result<Arc<AppSupervisor>, SessionError> {
        match self.supervisor.get() {
            Some(Ok(supervisor)) => Ok(supervisor.clone()),
            Some(Err(why)) => Err(why.clone()),
            None => Err(SessionError::new("log_unavailable", "the session supervisor has not started yet")),
        }
    }
}

impl Default for SessionsState {
    fn default() -> SessionsState {
        SessionsState::new()
    }
}

/// Runs `work` on a thread meant for waiting, with the supervisor.
async fn with_supervisor<T: Send + 'static>(state: &SessionsState, work: impl FnOnce(&AppSupervisor) -> Result<T, SessionError> + Send + 'static) -> Result<T, SessionError> {
    let supervisor = state.get()?;
    tauri::async_runtime::spawn_blocking(move || work(&supervisor)).await.map_err(|e| SessionError::new("unexpected", format!("the call did not finish: {e}")))?
}

#[tauri::command]
pub async fn session_list(state: State<'_, SessionsState>) -> Result<Vec<SessionSummary>, SessionError> {
    with_supervisor(&state, |s| s.list()).await
}

#[tauri::command]
pub async fn session_start(state: State<'_, SessionsState>, cwd: String) -> Result<StartedSession, SessionError> {
    with_supervisor(&state, move |s| s.start(&cwd)).await
}

#[tauri::command]
pub async fn session_send(state: State<'_, SessionsState>, session_id: String, text: String) -> Result<Vec<Event>, SessionError> {
    with_supervisor(&state, move |s| s.send(&session_id, &text)).await
}

#[tauri::command]
pub async fn session_interrupt(state: State<'_, SessionsState>, session_id: String) -> Result<Vec<Event>, SessionError> {
    with_supervisor(&state, move |s| s.interrupt(&session_id)).await
}

#[tauri::command]
pub async fn session_answer(state: State<'_, SessionsState>, session_id: String, request_id: String, allow: bool) -> Result<Vec<Event>, SessionError> {
    with_supervisor(&state, move |s| s.answer(&session_id, &request_id, allow)).await
}

#[tauri::command]
pub async fn session_end(state: State<'_, SessionsState>, session_id: String) -> Result<Vec<Event>, SessionError> {
    with_supervisor(&state, move |s| s.end(&session_id)).await
}

#[tauri::command]
pub async fn session_resume(state: State<'_, SessionsState>, session_id: String) -> Result<Vec<Event>, SessionError> {
    with_supervisor(&state, move |s| s.resume(&session_id)).await
}

#[tauri::command]
pub async fn session_replay(state: State<'_, SessionsState>, session_id: String, after_seq: u64) -> Result<Vec<Event>, SessionError> {
    with_supervisor(&state, move |s| s.replay(&session_id, after_seq)).await
}
