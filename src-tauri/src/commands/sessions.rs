//! The webview's commands for agent sessions (work orders 2e5a9944 and f079d789). Each is one function of `AppSupervisor`, run off the
//! window's thread (a message waits for the backend, which may take a while to start), and nothing more: no command here takes
//! a supervisor request as text and none grants an "allow always" (see `app_supervisor`).
//!
//! `SessionsState` holds the supervisor, or the reason there is none. The app still opens when the sessions log cannot, and
//! every command then says why, instead of the app failing to start or a command failing with nothing said.

use std::sync::{Arc, OnceLock};

use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State};

use crate::app_supervisor::{AppSupervisor, DispatchedCommand, Forwarder, SessionError, StartedSession, ThreadDispatch};
use crate::supervisor::event_log::{Thread, ThreadEvent, ThreadMember};
use crate::supervisor::protocol::{Event, SessionSummary};

pub struct SessionsState {
    supervisor: OnceLock<Result<Arc<AppSupervisor>, SessionError>>,
    forwarder: std::sync::Mutex<Option<Forwarder>>,
}

impl SessionsState {
    pub fn new() -> SessionsState {
        SessionsState { supervisor: OnceLock::new(), forwarder: std::sync::Mutex::new(None) }
    }

    /// Builds the supervisor from the app's data directory. Called once, at start. No event is sent anywhere until the window asks
    /// for them with `session_watch`: a Tauri event would need a permission for the window to listen, and the window has none.
    pub fn start(&self, app: &AppHandle) {
        let opened = match app.path().app_data_dir() {
            Ok(dir) => AppSupervisor::open_in_app(&dir).map(Arc::new),
            Err(e) => Err(SessionError::new("log_unavailable", format!("the app's data directory is not known: {e}"))),
        };
        if let Ok(supervisor) = &opened {
            for (session, why) in supervisor.damaged() {
                log::warn!("session {session} is set aside: {why}");
            }
        } else if let Err(why) = &opened {
            log::error!("sessions are unavailable: {why}");
        }
        self.install(opened);
    }

    /// Keeps the supervisor, or the reason there is none. The first call wins.
    pub fn install(&self, opened: Result<Arc<AppSupervisor>, SessionError>) {
        // the hand-offs the agents make are delivered from here on (ADR 0022)
        if let Ok(supervisor) = &opened {
            supervisor.attach_delivery();
            supervisor.watch_turns();
        }
        let _ = self.supervisor.set(opened);
    }

    /// Hands every event the supervisor appends from now on to `deliver`, in order. The supervisor is listened to before this
    /// returns, so an event that follows is not missed. One watcher at a time: the one that was watching is ended, so a page that
    /// reloads and asks again does not leave a second feed behind.
    pub fn watch(&self, deliver: impl Fn(Event) + Send + 'static) -> Result<(), SessionError> {
        let supervisor = self.get()?;
        let forwarder = supervisor.forward_events(deliver);
        let earlier = self.forwarder.lock().unwrap_or_else(|e| e.into_inner()).replace(forwarder);
        // dropped here, outside the lock: ending it waits for its thread
        drop(earlier);
        Ok(())
    }

    /// Stops the active event forwarder without ending running sessions (called on webview reload).
    pub fn stop_watch(&self) {
        let earlier = self.forwarder.lock().unwrap_or_else(|e| e.into_inner()).take();
        drop(earlier);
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
pub(crate) async fn with_supervisor<T: Send + 'static>(state: &SessionsState, work: impl FnOnce(&AppSupervisor) -> Result<T, SessionError> + Send + 'static) -> Result<T, SessionError> {
    let supervisor = state.get()?;
    tauri::async_runtime::spawn_blocking(move || work(&supervisor)).await.map_err(|e| SessionError::new("unexpected", format!("the call did not finish: {e}")))?
}

#[tauri::command]
pub async fn session_list(state: State<'_, SessionsState>) -> Result<Vec<SessionSummary>, SessionError> {
    with_supervisor(&state, |s| s.list()).await
}

#[tauri::command]
pub async fn session_start(state: State<'_, SessionsState>, cwd: String, backend: Option<String>) -> Result<StartedSession, SessionError> {
    with_supervisor(&state, move |s| s.start_selected(&cwd, backend.as_deref())).await
}

/// Starts the chosen registered backend and sends a reviewed owner message through its supervisor.
#[tauri::command]
pub async fn session_dispatch(state: State<'_, SessionsState>, cwd: String, text: String, backend: Option<String>, agent_id: Option<String>) -> Result<DispatchedCommand, SessionError> {
    with_supervisor(&state, move |s| s.dispatch_command(&cwd, &text, backend.as_deref(), agent_id.as_deref())).await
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

#[tauri::command]
pub async fn thread_list(state: State<'_, SessionsState>, cwd: String) -> Result<Vec<Thread>, SessionError> {
    with_supervisor(&state, move |s| s.list_threads(&cwd)).await
}

#[tauri::command]
pub async fn thread_create(state: State<'_, SessionsState>, cwd: String, title: String) -> Result<Thread, SessionError> {
    with_supervisor(&state, move |s| s.create_thread(&cwd, &title)).await
}

#[tauri::command]
pub async fn thread_delete(state: State<'_, SessionsState>, thread_id: String, cwd: String) -> Result<(), SessionError> {
    with_supervisor(&state, move |s| s.delete_thread(&thread_id, &cwd)).await
}

#[tauri::command]
pub async fn thread_members(state: State<'_, SessionsState>, thread_id: String, cwd: String, after_session_id: Option<String>) -> Result<Vec<ThreadMember>, SessionError> {
    with_supervisor(&state, move |s| s.thread_members(&thread_id, &cwd, after_session_id.as_deref())).await
}

#[tauri::command]
pub async fn thread_events(state: State<'_, SessionsState>, thread_id: String, cwd: String, after_id: u64, before_id: Option<u64>) -> Result<Vec<ThreadEvent>, SessionError> {
    with_supervisor(&state, move |s| s.thread_events(&thread_id, &cwd, after_id, before_id)).await
}

#[tauri::command]
pub async fn thread_attach(state: State<'_, SessionsState>, thread_id: String, cwd: String, session_id: String) -> Result<u64, SessionError> {
    with_supervisor(&state, move |s| s.attach_thread_session(&thread_id, &cwd, &session_id)).await
}

#[tauri::command]
pub async fn thread_send(state: State<'_, SessionsState>, thread_id: String, cwd: String, agent_id: String, text: String) -> Result<ThreadDispatch, SessionError> {
    with_supervisor(&state, move |s| s.send_thread_message(&thread_id, &cwd, &agent_id, &text)).await
}

/// The window asks for every session event from now on, sent down a channel it opens (as the terminal and the git watch do, so
/// that the window needs no permission to listen). One feed at a time: a second call ends the first. Answers once the feed is
/// listening, so the window can read the sessions next and miss nothing.
#[tauri::command]
pub async fn session_watch(state: State<'_, SessionsState>, on_event: Channel<Event>) -> Result<(), SessionError> {
    watch_into(&state, on_event)
}

/// What `session_watch` does, apart from the window's state: every event goes down the channel. (A test runs this with a channel
/// of its own: a mock app cannot run in the tests on Windows.)
pub fn watch_into(state: &SessionsState, on_event: Channel<Event>) -> Result<(), SessionError> {
    // a send to a page that is gone is dropped, and said once so that a feed which stopped arriving leaves a line in the log
    let said = std::sync::atomic::AtomicBool::new(false);
    state.watch(move |event| {
        if let Err(error) = on_event.send(event) {
            if !said.swap(true, std::sync::atomic::Ordering::Relaxed) {
                log::warn!("a session event could not be sent to the window, and later ones are dropped without a line: {error}");
            }
        }
    })
}
