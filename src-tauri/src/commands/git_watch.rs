//! Tells the webview that a repository's files changed, so its git panel can ask again.
//!
//! A message carries no data: it means "something changed, look again". The watcher waits for a quiet
//! moment (`QUIET`) before it speaks, and never speaks more often than once per `MIN_GAP`, so a build that
//! writes thousands of files costs a handful of refreshes, not thousands.
//!
//! Changes inside `.git` are ignored except the index, `HEAD` and `refs`, which is where staging, committing
//! and switching branches show up. Reading status never writes to the repository (see `git.rs`), so a refresh
//! does not wake the watcher it came from.
//!
//! Known limit: files git ignores (build output, `node_modules`) are watched like any other, so a build in
//! such a directory causes refreshes, rate-limited as above.
//!
//! A watcher belongs to the webview that started it and ends when that webview starts a new page or its
//! window closes; at most `MAX_WATCHERS` run at once.

use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use notify::{Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::{State, Webview};

use super::git::{toplevel, GitError};

pub const MAX_WATCHERS: usize = 4;
/// How long the repository must be quiet before a message is sent.
pub const QUIET: Duration = Duration::from_millis(300);
/// The shortest time between two messages from one watcher.
pub const MIN_GAP: Duration = Duration::from_millis(500);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WatchError {
    Git(GitError),
    TooMany(usize),
    Failed(String),
}

impl std::fmt::Display for WatchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WatchError::Git(e) => write!(f, "{e}"),
            WatchError::TooMany(n) => write!(f, "too many repositories are being watched ({n})"),
            WatchError::Failed(why) => write!(f, "could not watch the repository: {why}"),
        }
    }
}

impl std::error::Error for WatchError {}

/// Called, from a watcher's own thread, when the repository changed.
pub type Notify = Arc<dyn Fn() + Send + Sync>;

struct Watch {
    owner: String,
    stop: Arc<AtomicBool>,
    /// Held so the operating system's watch lasts as long as this entry does.
    _watcher: RecommendedWatcher,
}

pub struct Watchers {
    watches: Mutex<HashMap<u32, Watch>>,
    next_id: Mutex<u32>,
}

impl Default for Watchers {
    fn default() -> Self {
        Self::new()
    }
}

/// Whether a changed path should wake the panel: everything outside `.git`, and inside it only the index,
/// `HEAD` and `refs`.
fn relevant(root: &Path, path: &Path) -> bool {
    let Ok(relative) = path.strip_prefix(root) else { return true };
    let mut parts = relative.components().filter_map(|c| match c {
        Component::Normal(name) => Some(name.to_string_lossy().into_owned()),
        _ => None,
    });
    match parts.next().as_deref() {
        Some(".git") => matches!(parts.next().as_deref(), Some("index") | Some("HEAD") | Some("refs")),
        _ => true,
    }
}

fn wakes(root: &Path, event: &Event) -> bool {
    if matches!(event.kind, EventKind::Access(_)) {
        return false;
    }
    event.paths.is_empty() || event.paths.iter().any(|p| relevant(root, p))
}

impl Watchers {
    pub fn new() -> Self {
        Self { watches: Mutex::new(HashMap::new()), next_id: Mutex::new(1) }
    }

    pub fn count(&self) -> usize {
        self.watches.lock().unwrap().len()
    }

    /// Starts watching the repository containing `repo` for `owner`, and returns the watcher's id.
    pub fn watch(&self, owner: &str, repo: &Path, notify: Notify) -> Result<u32, WatchError> {
        let root = toplevel(repo).map_err(WatchError::Git)?;
        // Events arrive with real paths, so compare against the real root.
        let root: PathBuf = root.canonicalize().unwrap_or(root);

        let mut watches = self.watches.lock().unwrap();
        if watches.len() >= MAX_WATCHERS {
            return Err(WatchError::TooMany(MAX_WATCHERS));
        }

        let (tx, rx) = mpsc::channel::<()>();
        let event_root = root.clone();
        let mut watcher = notify::recommended_watcher(move |event: notify::Result<Event>| {
            if let Ok(event) = event {
                if wakes(&event_root, &event) {
                    let _ = tx.send(());
                }
            }
        })
        .map_err(|e| WatchError::Failed(e.to_string()))?;
        watcher.watch(&root, RecursiveMode::Recursive).map_err(|e| WatchError::Failed(e.to_string()))?;

        let stop = Arc::new(AtomicBool::new(false));
        let stopped = Arc::clone(&stop);
        std::thread::Builder::new()
            .name("git-watch".into())
            .spawn(move || debounce(rx, stopped, notify))
            .map_err(|e| WatchError::Failed(e.to_string()))?;

        let id = {
            let mut next = self.next_id.lock().unwrap();
            let id = *next;
            *next += 1;
            id
        };
        watches.insert(id, Watch { owner: owner.to_string(), stop, _watcher: watcher });
        Ok(id)
    }

    /// Ends one watcher. Returns false if there was none with that id.
    pub fn stop(&self, id: u32) -> bool {
        match self.watches.lock().unwrap().remove(&id) {
            Some(watch) => {
                watch.stop.store(true, Ordering::SeqCst);
                true
            }
            None => false,
        }
    }

    /// Ends every watcher `owner` started: a page that reloads has lost its channels and its ids.
    pub fn stop_owned_by(&self, owner: &str) {
        let mut watches = self.watches.lock().unwrap();
        watches.retain(|_, watch| {
            let mine = watch.owner == owner;
            if mine {
                watch.stop.store(true, Ordering::SeqCst);
            }
            !mine
        });
    }

    pub fn stop_all(&self) {
        let mut watches = self.watches.lock().unwrap();
        for watch in watches.values() {
            watch.stop.store(true, Ordering::SeqCst);
        }
        watches.clear();
    }
}

/// Waits for events, then for a quiet moment, then speaks once; and not again within `MIN_GAP`.
fn debounce(events: mpsc::Receiver<()>, stopped: Arc<AtomicBool>, notify: Notify) {
    let mut last_spoke: Option<Instant> = None;
    loop {
        // Wait for something to happen, looking up now and then to see whether we were stopped.
        loop {
            if stopped.load(Ordering::SeqCst) {
                return;
            }
            match events.recv_timeout(Duration::from_millis(100)) {
                Ok(()) => break,
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
        // Keep waiting while more arrives; speak once it has been quiet for QUIET.
        loop {
            match events.recv_timeout(QUIET) {
                Ok(()) => continue,
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
        if let Some(at) = last_spoke {
            let wait = MIN_GAP.saturating_sub(at.elapsed());
            if !wait.is_zero() {
                std::thread::sleep(wait);
            }
        }
        if stopped.load(Ordering::SeqCst) {
            return;
        }
        notify();
        last_spoke = Some(Instant::now());
    }
}

// ---- the commands the webview calls ------------------------------------------------------------------

/// The managed state holding every running watcher.
pub struct GitWatchState(pub Arc<Watchers>);

fn channel_notify(channel: Channel<InvokeResponseBody>) -> Notify {
    Arc::new(move || {
        let _ = channel.send(InvokeResponseBody::Json(serde_json::json!({ "changed": true }).to_string()));
    })
}

/// Starts a watcher; `on_change` receives `{"changed": true}` whenever the repository's files change. Async
/// because finding the repository runs git, which must not run on the main thread.
#[tauri::command]
pub async fn git_watch(
    state: State<'_, GitWatchState>,
    webview: Webview,
    repo: String,
    on_change: Channel<InvokeResponseBody>,
) -> Result<u32, String> {
    let watchers = Arc::clone(&state.0);
    let owner = webview.label().to_string();
    tauri::async_runtime::spawn_blocking(move || {
        watchers.watch(&owner, Path::new(&repo), channel_notify(on_change)).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| format!("could not start the watcher: {e}"))?
}

#[tauri::command]
pub fn git_unwatch(state: State<'_, GitWatchState>, id: u32) -> Result<(), String> {
    if state.0.stop(id) {
        Ok(())
    } else {
        Err(format!("no such watcher: {id}"))
    }
}
