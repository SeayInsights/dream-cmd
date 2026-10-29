//! Tells the webview that a repository's files changed, so its git panel can ask again.
//!
//! A message carries no data: it means "something changed, look again". The watcher waits for a quiet
//! moment (`QUIET`) before it speaks, and never speaks more often than once per `MIN_GAP`, so a build that
//! writes thousands of files costs a handful of refreshes, not thousands.
//!
//! Changes inside git's own directory are ignored except the index, `HEAD`, `refs` and `packed-refs`, which is
//! where staging, committing and switching branches show up. That directory is `.git` inside the working tree
//! in an ordinary repository; in a linked worktree or a submodule `.git` is only a file and the real directory
//! is elsewhere, so it is found with git and watched too. Reading status never writes to the repository (see
//! `git.rs`), so a refresh does not wake the watcher it came from.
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

use super::git::{git_dirs, toplevel, GitError};

pub const MAX_WATCHERS: usize = 4;
/// How long the repository must be quiet before a message is sent.
pub const QUIET: Duration = Duration::from_millis(300);
/// The shortest time between two messages from one watcher.
pub const MIN_GAP: Duration = Duration::from_millis(500);
/// The longest a message is held back waiting for the changes to stop: past this it is sent even though they have
/// not, so a steady stream of changes cannot keep the panel from ever refreshing.
pub const MAX_WAIT: Duration = Duration::from_secs(2);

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

/// The moments in starting a watcher where a page can go away; `watch_pausing` reports them so a test can make
/// that happen exactly there.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WatchStage {
    /// Git has been asked where the repository and its directories are; nothing is watched yet.
    GitDone,
    /// The operating system's watch is running; the watcher is not registered yet.
    SetupDone,
}

struct Watch {
    owner: String,
    stop: Arc<AtomicBool>,
    /// Held so the operating system's watch lasts as long as this entry does.
    _watcher: RecommendedWatcher,
}

struct Registry {
    watches: HashMap<u32, Watch>,
    /// Bumped each time an owner's watchers are ended, and for every owner when all are: a watcher that was
    /// still starting when that happened belongs to a page that is gone, and is not kept.
    owner_generations: HashMap<String, u64>,
    all_generation: u64,
    /// Watchers being set up right now: they count toward the cap, but setting one up (which can take a while on
    /// a big tree) happens without the registry locked.
    starting: usize,
}

pub struct Watchers {
    registry: Mutex<Registry>,
    next_id: Mutex<u32>,
}

/// A place in the registry held while a watcher is set up; it is given back if the setup fails.
struct Slot<'a> {
    registry: &'a Mutex<Registry>,
    used: bool,
}

impl Drop for Slot<'_> {
    fn drop(&mut self) {
        if !self.used {
            self.registry.lock().unwrap().starting -= 1;
        }
    }
}

impl Default for Watchers {
    fn default() -> Self {
        Self::new()
    }
}

/// Whether a changed path should wake the panel: inside one of git's own directories only the index, `HEAD`,
/// `refs` and `packed-refs`; anywhere else, everything.
fn relevant(git_dirs: &[PathBuf], path: &Path) -> bool {
    for dir in git_dirs {
        if let Ok(relative) = path.strip_prefix(dir) {
            let first = relative.components().find_map(|c| match c {
                Component::Normal(name) => Some(name.to_string_lossy().into_owned()),
                _ => None,
            });
            return matches!(first.as_deref(), Some("index") | Some("HEAD") | Some("refs") | Some("packed-refs"));
        }
    }
    true
}

fn wakes(git_dirs: &[PathBuf], event: &Event) -> bool {
    if matches!(event.kind, EventKind::Access(_)) {
        return false;
    }
    event.paths.is_empty() || event.paths.iter().any(|p| relevant(git_dirs, p))
}

/// Whether something the backend reported should wake the panel. A failure of the backend itself does: the watcher
/// may have stopped working, and the panel's own refresh then shows whether git still answers.
fn wake_for(git_dirs: &[PathBuf], event: notify::Result<Event>) -> bool {
    match event {
        Ok(event) => wakes(git_dirs, &event),
        Err(_) => true,
    }
}

fn real(path: PathBuf) -> PathBuf {
    path.canonicalize().unwrap_or(path)
}

impl Watchers {
    pub fn new() -> Self {
        Self {
            registry: Mutex::new(Registry { watches: HashMap::new(), owner_generations: HashMap::new(), all_generation: 0, starting: 0 }),
            next_id: Mutex::new(1),
        }
    }

    pub fn count(&self) -> usize {
        self.registry.lock().unwrap().watches.len()
    }

    /// Starts watching the repository containing `repo` for `owner`, and returns the watcher's id.
    pub fn watch(&self, owner: &str, repo: &Path, notify: Notify) -> Result<u32, WatchError> {
        self.watch_pausing(owner, repo, notify, &|_| {})
    }

    /// `watch`, calling `pause` at each `WatchStage`. Those are the moments where a page can go away while its
    /// watcher starts; this lets a test make that happen at the right time.
    #[doc(hidden)]
    pub fn watch_pausing(&self, owner: &str, repo: &Path, notify: Notify, pause: &dyn Fn(WatchStage)) -> Result<u32, WatchError> {
        // Whether the page is still there is decided against how things stood when it asked, before any slow call.
        let (all_generation, owner_generation) = {
            let registry = self.registry.lock().unwrap();
            (registry.all_generation, registry.owner_generations.get(owner).copied().unwrap_or(0))
        };
        // Events arrive with real paths, so everything is compared as a real path.
        let root = real(toplevel(repo).map_err(WatchError::Git)?);
        let dirs = git_dirs(&root).map_err(WatchError::Git)?;
        let git_dir = real(dirs.git_dir);
        let common_dir = real(dirs.common_dir);
        let mut special = vec![git_dir.clone()];
        if common_dir != git_dir {
            special.push(common_dir.clone());
        }
        pause(WatchStage::GitDone);

        // Take a place in the registry now, and set up without holding it: on a big tree setting up takes a
        // while, and the registry is also used on the thread that draws the window.
        {
            let mut registry = self.registry.lock().unwrap();
            if registry.watches.len() + registry.starting >= MAX_WATCHERS {
                return Err(WatchError::TooMany(MAX_WATCHERS));
            }
            registry.starting += 1;
        }
        let mut slot = Slot { registry: &self.registry, used: false };

        let (tx, rx) = mpsc::channel::<()>();
        let event_dirs = special.clone();
        let mut watcher = notify::recommended_watcher(move |event: notify::Result<Event>| {
            if wake_for(&event_dirs, event) {
                let _ = tx.send(());
            }
        })
        .map_err(|e| WatchError::Failed(e.to_string()))?;
        let failed = |e: notify::Error| WatchError::Failed(e.to_string());
        watcher.watch(&root, RecursiveMode::Recursive).map_err(failed)?;
        // In a linked worktree or a submodule git's own directory is outside the working tree, so it has to be
        // watched on its own: its top level (the index and HEAD) and the shared refs.
        for dir in &special {
            if !dir.starts_with(&root) {
                watcher.watch(dir, RecursiveMode::NonRecursive).map_err(failed)?;
            }
        }
        if !common_dir.starts_with(&root) {
            let refs = common_dir.join("refs");
            if refs.is_dir() {
                watcher.watch(&refs, RecursiveMode::Recursive).map_err(failed)?;
            }
        }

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
        pause(WatchStage::SetupDone);
        let mut registry = self.registry.lock().unwrap();
        registry.starting -= 1;
        slot.used = true;
        // The page that asked for this watcher went away while it was starting (its other watchers were ended
        // then, and this one was not in the registry to be ended): it has no channel to report to.
        if registry.all_generation != all_generation || registry.owner_generations.get(owner).copied().unwrap_or(0) != owner_generation {
            stop.store(true, Ordering::SeqCst);
            return Err(WatchError::Failed("the page that asked for this watcher is gone".into()));
        }
        registry.watches.insert(id, Watch { owner: owner.to_string(), stop, _watcher: watcher });
        Ok(id)
    }

    /// Ends one watcher. Returns false if there was none with that id.
    pub fn stop(&self, id: u32) -> bool {
        match self.registry.lock().unwrap().watches.remove(&id) {
            Some(watch) => {
                watch.stop.store(true, Ordering::SeqCst);
                true
            }
            None => false,
        }
    }

    /// Ends every watcher `owner` started: a page that reloads has lost its channels and its ids.
    pub fn stop_owned_by(&self, owner: &str) {
        let mut registry = self.registry.lock().unwrap();
        *registry.owner_generations.entry(owner.to_string()).or_insert(0) += 1;
        registry.watches.retain(|_, watch| {
            let mine = watch.owner == owner;
            if mine {
                watch.stop.store(true, Ordering::SeqCst);
            }
            !mine
        });
    }

    pub fn stop_all(&self) {
        let mut registry = self.registry.lock().unwrap();
        registry.all_generation += 1;
        for watch in registry.watches.values() {
            watch.stop.store(true, Ordering::SeqCst);
        }
        registry.watches.clear();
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
        // Keep waiting while more arrives; speak once it has been quiet for QUIET, or once MAX_WAIT has passed
        // since the first change, whichever comes first.
        let first = Instant::now();
        loop {
            match events.recv_timeout(QUIET) {
                Ok(()) if first.elapsed() >= MAX_WAIT => break,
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
        // A page that was reloaded or closed has no channel any more, and its watchers are ended with it; a message
        // that cannot be delivered is expected then, so it is noted at debug level and not treated as an error.
        if let Err(e) = channel.send(InvokeResponseBody::Json(serde_json::json!({ "changed": true }).to_string())) {
            log::debug!("a repository change message was not delivered: {e}");
        }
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

#[cfg(test)]
mod tests {
    use super::*;
    use notify::event::{AccessKind, CreateKind, ModifyKind};

    fn event(kind: EventKind, path: &str) -> Event {
        Event::new(kind).add_path(PathBuf::from(path))
    }

    // The backend failing (a watch limit reached, a watched folder removed) is not "nothing happened". The watcher
    // goes quiet when it fails, so the panel is told to look again, and its own refresh then shows whether git still
    // answers.
    #[test]
    fn an_error_from_the_watching_backend_wakes_the_panel() {
        assert!(wake_for(&[], Err(notify::Error::generic("the watch limit was reached"))));
    }

    #[test]
    fn a_change_wakes_it_and_a_read_does_not() {
        let dirs = [PathBuf::from("/repo/.git")];
        assert!(wake_for(&dirs, Ok(event(EventKind::Modify(ModifyKind::Any), "/repo/a.txt"))));
        assert!(wake_for(&dirs, Ok(event(EventKind::Create(CreateKind::File), "/repo/b.txt"))));
        assert!(!wake_for(&dirs, Ok(event(EventKind::Access(AccessKind::Any), "/repo/a.txt"))));
        assert!(!wake_for(&dirs, Ok(event(EventKind::Modify(ModifyKind::Any), "/repo/.git/objects/ab/cd"))));
        assert!(wake_for(&dirs, Ok(event(EventKind::Modify(ModifyKind::Any), "/repo/.git/index"))));
    }
}