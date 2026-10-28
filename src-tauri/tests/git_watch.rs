// Tests of the repository watcher (work order 48833317): real repositories, the operating system's own file
// watching, and a counter standing in for the webview's channel.
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use dream_command_lib::commands::git::{status, GitError};
use dream_command_lib::commands::git_watch::{Notify, WatchError, WatchStage, Watchers, MAX_WATCHERS, MAX_WAIT, MIN_GAP};

struct Repo {
    dir: PathBuf,
}

fn git_in(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .current_dir(dir)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_AUTHOR_NAME", "Test")
        .env("GIT_AUTHOR_EMAIL", "test@example.com")
        .env("GIT_COMMITTER_NAME", "Test")
        .env("GIT_COMMITTER_EMAIL", "test@example.com")
        .output()
        .expect("git must be installed to run these tests");
    assert!(out.status.success(), "git {args:?} failed: {}", String::from_utf8_lossy(&out.stderr));
}

fn force_remove(dir: &Path) {
    fn unlock(dir: &Path) {
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if let Ok(meta) = std::fs::symlink_metadata(&path) {
                    let mut permissions = meta.permissions();
                    #[allow(clippy::permissions_set_readonly_false)]
                    permissions.set_readonly(false);
                    let _ = std::fs::set_permissions(&path, permissions);
                    if meta.is_dir() {
                        unlock(&path);
                    }
                }
            }
        }
    }
    unlock(dir);
    let _ = std::fs::remove_dir_all(dir);
}

impl Repo {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("git-watch-{}-{tag}", std::process::id()));
        force_remove(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let repo = Repo { dir };
        git_in(&repo.dir, &["init", "-q", "-b", "main"]);
        git_in(&repo.dir, &["config", "user.name", "Test"]);
        git_in(&repo.dir, &["config", "user.email", "test@example.com"]);
        git_in(&repo.dir, &["config", "commit.gpgsign", "false"]);
        git_in(&repo.dir, &["config", "core.autocrlf", "false"]);
        repo.write("a.txt", "one\n");
        git_in(&repo.dir, &["add", "-A"]);
        git_in(&repo.dir, &["commit", "-q", "-m", "first"]);
        repo
    }

    fn write(&self, relative: &str, content: &str) {
        let path = self.dir.join(relative);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(path, content).unwrap();
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        force_remove(&self.dir);
    }
}

fn counter() -> (Arc<AtomicUsize>, Notify) {
    let count = Arc::new(AtomicUsize::new(0));
    let inner = Arc::clone(&count);
    (count, Arc::new(move || {
        inner.fetch_add(1, Ordering::SeqCst);
    }))
}

fn wait_until(what: &str, limit: Duration, condition: impl Fn() -> bool) {
    let deadline = Instant::now() + limit;
    while !condition() {
        assert!(Instant::now() < deadline, "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(25));
    }
}

/// Lets what a test has just done (and the watcher's own start-up) go quiet, then starts counting from zero.
fn settle(count: &AtomicUsize) {
    std::thread::sleep(Duration::from_millis(1500));
    count.store(0, Ordering::SeqCst);
}

const WAIT: Duration = Duration::from_secs(20);

#[test]
fn a_change_to_a_working_tree_file_is_reported() {
    let repo = Repo::new("change");
    let watchers = Watchers::new();
    let (count, notify) = counter();
    watchers.watch("page", &repo.dir, notify).expect("watch");
    settle(&count);
    repo.write("a.txt", "two\n");
    wait_until("a message for the change", WAIT, || count.load(Ordering::SeqCst) >= 1);
}

#[test]
fn a_new_file_in_a_new_directory_is_reported() {
    let repo = Repo::new("newdir");
    let watchers = Watchers::new();
    let (count, notify) = counter();
    watchers.watch("page", &repo.dir, notify).expect("watch");
    settle(&count);
    repo.write("brand/new/dir/f.txt", "x\n");
    wait_until("a message for the new file", WAIT, || count.load(Ordering::SeqCst) >= 1);
}

#[test]
fn staging_and_committing_are_reported_through_the_index_and_refs() {
    let repo = Repo::new("stage");
    let watchers = Watchers::new();
    let (count, notify) = counter();
    repo.write("a.txt", "two\n");
    watchers.watch("page", &repo.dir, notify).expect("watch");
    settle(&count);
    git_in(&repo.dir, &["add", "a.txt"]);
    wait_until("a message for staging", WAIT, || count.load(Ordering::SeqCst) >= 1);
    settle(&count);
    git_in(&repo.dir, &["commit", "-q", "-m", "second"]);
    wait_until("a message for the commit", WAIT, || count.load(Ordering::SeqCst) >= 1);
}

// Creating a branch touches only refs; switching to it touches only HEAD (the files and the index are the
// same on both branches). Each must be reported on its own, or the panel's branch name goes stale.
#[test]
fn creating_a_branch_is_reported_through_refs() {
    let repo = Repo::new("branch");
    let watchers = Watchers::new();
    let (count, notify) = counter();
    watchers.watch("page", &repo.dir, notify).expect("watch");
    settle(&count);
    git_in(&repo.dir, &["branch", "topic"]);
    wait_until("a message for the new branch", WAIT, || count.load(Ordering::SeqCst) >= 1);
}

#[test]
fn switching_branches_is_reported_through_head() {
    let repo = Repo::new("switch");
    git_in(&repo.dir, &["branch", "topic"]);
    let watchers = Watchers::new();
    let (count, notify) = counter();
    watchers.watch("page", &repo.dir, notify).expect("watch");
    settle(&count);
    // a symbolic ref update writes HEAD alone: no file and no index entry changes
    git_in(&repo.dir, &["symbolic-ref", "HEAD", "refs/heads/topic"]);
    wait_until("a message for the branch switch", WAIT, || count.load(Ordering::SeqCst) >= 1);
}

// While changes keep coming, the watcher waits; it speaks once, after they stop.
#[test]
fn a_steady_trickle_of_changes_is_one_message_after_it_stops() {
    let repo = Repo::new("trickle");
    let watchers = Watchers::new();
    let (count, notify) = counter();
    watchers.watch("page", &repo.dir, notify).expect("watch");
    settle(&count);
    for i in 0..15 {
        repo.write("a.txt", &format!("v{i}\n"));
        std::thread::sleep(Duration::from_millis(100));
    }
    wait_until("the message after the trickle", WAIT, || count.load(Ordering::SeqCst) >= 1);
    std::thread::sleep(Duration::from_millis(1500));
    let n = count.load(Ordering::SeqCst);
    assert!(n <= 2, "changes 100 ms apart for 1.5 s produced {n} messages; the watcher should wait for quiet");
}

// Waiting for quiet must not wait forever. A process that writes inside the repository more often than the quiet
// period (a dev server's log, a build into an ignored folder) would otherwise keep the panel from ever
// refreshing, with nothing to say it is out of date.
#[test]
fn a_steady_stream_of_changes_still_gets_a_message_within_a_bounded_time() {
    let repo = Repo::new("stream");
    let watchers = Watchers::new();
    let times = Arc::new(std::sync::Mutex::new(Vec::<Instant>::new()));
    let recorder = Arc::clone(&times);
    let notify: Notify = Arc::new(move || recorder.lock().unwrap().push(Instant::now()));
    watchers.watch("page", &repo.dir, notify).expect("watch");
    std::thread::sleep(Duration::from_millis(1500));
    times.lock().unwrap().clear();
    let started = Instant::now();
    // changes every 20 ms, far closer together than the quiet period (so that a busy machine cannot open a gap
    // longer than it), for well over the longest wait
    let stream_for = MAX_WAIT * 3;
    let mut i = 0;
    while started.elapsed() < stream_for {
        repo.write("a.txt", &format!("v{i}\n"));
        i += 1;
        std::thread::sleep(Duration::from_millis(20));
    }
    let times = times.lock().unwrap();
    let first = times.first().expect("no message at all while changes kept arriving");
    let waited = first.duration_since(started);
    // the first message comes about MAX_WAIT after the first change, not after the stream ends
    assert!(waited < MAX_WAIT + Duration::from_secs(2), "the first message came {waited:?} after the first change");
    assert!(times.len() >= 2, "only {} message(s) in {stream_for:?} of steady changes", times.len());
}

#[test]
fn a_burst_of_changes_becomes_a_few_messages() {
    let repo = Repo::new("burst");
    let watchers = Watchers::new();
    let (count, notify) = counter();
    watchers.watch("page", &repo.dir, notify).expect("watch");
    settle(&count);
    for i in 0..200 {
        repo.write(&format!("burst/f{i:03}.txt"), "x\n");
    }
    wait_until("at least one message", WAIT, || count.load(Ordering::SeqCst) >= 1);
    std::thread::sleep(Duration::from_millis(2500));
    let n = count.load(Ordering::SeqCst);
    assert!(n <= 6, "200 changes written in a burst produced {n} messages");
}

#[test]
fn two_messages_are_never_closer_than_the_minimum_gap() {
    let repo = Repo::new("gap");
    let watchers = Watchers::new();
    let times = Arc::new(std::sync::Mutex::new(Vec::<Instant>::new()));
    let recorder = Arc::clone(&times);
    let notify: Notify = Arc::new(move || recorder.lock().unwrap().push(Instant::now()));
    watchers.watch("page", &repo.dir, notify).expect("watch");
    std::thread::sleep(Duration::from_millis(1500));
    times.lock().unwrap().clear();
    // changes spaced just past the quiet period, so each would cause a message of its own
    for i in 0..4 {
        repo.write("a.txt", &format!("v{i}\n"));
        std::thread::sleep(Duration::from_millis(450));
    }
    std::thread::sleep(Duration::from_millis(2000));
    let times = times.lock().unwrap();
    assert!(times.len() >= 2, "the test needs at least two messages to mean anything, got {}", times.len());
    // The writes are 450 ms apart, so without the limit the messages would be about 450 ms apart; with it,
    // never closer than MIN_GAP.
    for pair in times.windows(2) {
        let gap = pair[1].duration_since(pair[0]);
        assert!(gap >= MIN_GAP, "two messages {gap:?} apart; the minimum is {MIN_GAP:?}");
    }
}

fn path_string(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

// In a linked worktree or a submodule `.git` is a file, and the index, HEAD and refs live in a directory
// elsewhere. A watcher on the working tree alone never hears staging or committing there, and the panel would
// go on showing what is no longer true with nothing to say it is out of date.
#[test]
fn staging_and_committing_in_a_linked_worktree_are_reported() {
    let main = Repo::new("wt-main");
    let linked = std::env::temp_dir().join(format!("git-watch-{}-wt-linked", std::process::id()));
    force_remove(&linked);
    git_in(&main.dir, &["worktree", "add", "-q", "-b", "topic", &path_string(&linked)]);
    assert!(linked.join(".git").is_file(), "the test needs `.git` to be a file, as in a linked worktree");

    let watchers = Watchers::new();
    let (count, notify) = counter();
    watchers.watch("page", &linked, notify).expect("watch");
    settle(&count);
    std::fs::write(linked.join("a.txt"), "changed in the worktree\n").unwrap();
    wait_until("a message for the edit", WAIT, || count.load(Ordering::SeqCst) >= 1);
    settle(&count);
    git_in(&linked, &["add", "a.txt"]);
    wait_until("a message for staging in the worktree", WAIT, || count.load(Ordering::SeqCst) >= 1);
    settle(&count);
    git_in(&linked, &["commit", "-q", "-m", "in the worktree"]);
    wait_until("a message for the commit in the worktree", WAIT, || count.load(Ordering::SeqCst) >= 1);
    watchers.stop_all();
    force_remove(&linked);
}

// A new branch changes only the refs, which a linked worktree shares with the main working tree and which
// live outside the worktree's own directory.
#[test]
fn a_ref_change_is_reported_in_a_linked_worktree() {
    let main = Repo::new("wt-refs");
    let linked = std::env::temp_dir().join(format!("git-watch-{}-wt-refs-linked", std::process::id()));
    force_remove(&linked);
    git_in(&main.dir, &["worktree", "add", "-q", "-b", "topic", &path_string(&linked)]);
    let watchers = Watchers::new();
    let (count, notify) = counter();
    watchers.watch("page", &linked, notify).expect("watch");
    settle(&count);
    git_in(&linked, &["branch", "another"]);
    wait_until("a message for the new branch", WAIT, || count.load(Ordering::SeqCst) >= 1);
    watchers.stop_all();
    force_remove(&linked);
}

// Several watchers starting at the same moment must not get past the cap together.
#[test]
fn watchers_starting_at_the_same_moment_still_respect_the_cap() {
    let repo = Repo::new("race");
    // a big tree, so that setting a watcher up takes long enough for the others to arrive meanwhile
    for i in 0..3000 {
        std::fs::create_dir_all(repo.dir.join(format!("d{:02}", i % 50)).join(format!("e{i}"))).unwrap();
    }
    let watchers = Arc::new(Watchers::new());
    let threads: Vec<_> = (0..8)
        .map(|_| {
            let w = Arc::clone(&watchers);
            let dir = repo.dir.clone();
            std::thread::spawn(move || w.watch("page", &dir, counter().1).is_ok())
        })
        .collect();
    let started = threads.into_iter().map(|t| t.join().unwrap()).filter(|ok| *ok).count();
    assert_eq!(started, MAX_WATCHERS, "{started} watchers started at once; the cap is {MAX_WATCHERS}");
    assert_eq!(watchers.count(), MAX_WATCHERS);
    watchers.stop_all();
}

#[test]
fn staging_in_a_submodule_is_reported() {
    let origin = Repo::new("sub-origin");
    let sup = Repo::new("sub-super");
    git_in(&sup.dir, &["-c", "protocol.file.allow=always", "submodule", "add", "-q", &path_string(&origin.dir), "sub"]);
    git_in(&sup.dir, &["commit", "-q", "-m", "add the submodule"]);
    let inside = sup.dir.join("sub");
    assert!(inside.join(".git").is_file(), "the test needs `.git` to be a file, as in a submodule");

    let watchers = Watchers::new();
    let (count, notify) = counter();
    watchers.watch("page", &inside, notify).expect("watch");
    settle(&count);
    std::fs::write(inside.join("a.txt"), "changed in the submodule\n").unwrap();
    wait_until("a message for the edit", WAIT, || count.load(Ordering::SeqCst) >= 1);
    settle(&count);
    git_in(&inside, &["add", "a.txt"]);
    wait_until("a message for staging in the submodule", WAIT, || count.load(Ordering::SeqCst) >= 1);
    watchers.stop_all();
}

// A page that reloads while one of its watchers is still being set up has lost the channel and the id that
// watcher would report to. It must not be left running, and it must not keep a place in the cap.
#[test]
fn a_watcher_still_starting_when_its_page_goes_away_is_ended() {
    let repo = Repo::new("starting");
    let watchers = Arc::new(Watchers::new());
    let (count, notify) = counter();
    let during = Arc::clone(&watchers);
    let outcome = watchers.watch_pausing("page", &repo.dir, notify, &move |stage| {
        if stage == WatchStage::SetupDone {
            during.stop_owned_by("page");
        }
    });
    assert!(outcome.is_err(), "a watcher for a page that went away was kept: {outcome:?}");
    assert_eq!(watchers.count(), 0);
    repo.write("a.txt", "changed\n");
    std::thread::sleep(Duration::from_millis(1500));
    assert_eq!(count.load(Ordering::SeqCst), 0, "a watcher that should have been ended spoke");

    // and the place it held was given back: the cap can still be filled
    for _ in 0..MAX_WATCHERS {
        watchers.watch("page", &repo.dir, counter().1).expect("a freed place can be used");
    }
    assert_eq!(watchers.count(), MAX_WATCHERS);
    watchers.stop_all();
}

// The page can go away while git is still being asked where the repository is, before any watcher exists. The
// generation that decides whether the page is still there is read before that, not after it.
#[test]
fn a_watcher_whose_page_went_away_while_git_was_being_asked_is_ended() {
    let repo = Repo::new("starting-early");
    let watchers = Arc::new(Watchers::new());
    let during = Arc::clone(&watchers);
    let outcome = watchers.watch_pausing("page", &repo.dir, counter().1, &move |stage| {
        if stage == WatchStage::GitDone {
            during.stop_owned_by("page");
        }
    });
    assert!(outcome.is_err(), "a watcher for a page that went away was kept: {outcome:?}");
    assert_eq!(watchers.count(), 0);
}

// A watcher that panics (or is otherwise abandoned) while starting must give its place back through the
// guard's Drop, not only on the paths that give it back by hand.
#[test]
fn a_setup_that_panics_gives_its_place_back() {
    let repo = Repo::new("slot-panic");
    let watchers = Watchers::new();
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        watchers.watch_pausing("page", &repo.dir, counter().1, &|stage| {
            if stage == WatchStage::SetupDone {
                panic!("the setup failed (this panic is the test)");
            }
        })
    }));
    assert!(outcome.is_err(), "the closure was meant to panic");
    assert_eq!(watchers.count(), 0);
    for _ in 0..MAX_WATCHERS {
        watchers.watch("page", &repo.dir, counter().1).expect("the place the panicking setup held was given back");
    }
    watchers.stop_all();
}

// The window closing ends every watcher, including one that is still starting.
#[test]
fn a_watcher_still_starting_when_the_window_closes_is_ended() {
    let repo = Repo::new("starting-all");
    let watchers = Arc::new(Watchers::new());
    let during = Arc::clone(&watchers);
    let outcome = watchers.watch_pausing("page", &repo.dir, counter().1, &move |stage| {
        if stage == WatchStage::SetupDone {
            during.stop_all();
        }
    });
    assert!(outcome.is_err(), "a watcher was kept after every watcher was ended: {outcome:?}");
    assert_eq!(watchers.count(), 0);
}

#[test]
fn a_watcher_for_another_page_is_kept_when_one_page_goes_away_during_its_setup() {
    let repo = Repo::new("starting-other");
    let watchers = Arc::new(Watchers::new());
    let during = Arc::clone(&watchers);
    let outcome = watchers.watch_pausing("page-2", &repo.dir, counter().1, &move |stage| {
        if stage == WatchStage::SetupDone {
            during.stop_owned_by("page-1");
        }
    });
    assert!(outcome.is_ok(), "{outcome:?}");
    assert_eq!(watchers.count(), 1);
    watchers.stop_all();
}

// `packed-refs` is where refs end up after `git pack-refs` or a clone; a change there alone (no loose ref moves)
// changes what the branch points to.
#[test]
fn a_change_to_packed_refs_alone_is_reported() {
    let repo = Repo::new("packed");
    let watchers = Watchers::new();
    let (count, notify) = counter();
    watchers.watch("page", &repo.dir, notify).expect("watch");
    settle(&count);
    std::fs::write(repo.dir.join(".git").join("packed-refs"), "# pack-refs with: peeled fully-peeled sorted \n").unwrap();
    wait_until("a message for packed-refs", WAIT, || count.load(Ordering::SeqCst) >= 1);
    watchers.stop_all();
}

// Setting up a watcher on a big tree can take a while; the registry's lock must not be held meanwhile, or
// everything that touches the registry (ending a page's watchers, on the thread that draws the window) waits.
#[test]
fn setting_up_a_watcher_does_not_hold_up_the_rest_of_the_registry() {
    let repo = Repo::new("bigtree");
    // Linux watches every directory one by one, so only a very big tree makes setting up slow there (about 0.8 s
    // for 30,000 directories); the other platforms watch a whole tree at once and set up quickly whatever its size.
    let directories = if cfg!(target_os = "linux") { 30_000 } else { 1_000 };
    for i in 0..directories {
        std::fs::create_dir_all(repo.dir.join(format!("d{:03}", i % 300)).join(format!("e{i}"))).unwrap();
    }
    let watchers = Arc::new(Watchers::new());
    let background = Arc::clone(&watchers);
    let dir = repo.dir.clone();
    let setup = std::thread::spawn(move || background.watch("page", &dir, counter().1).map(|_| ()));
    std::thread::sleep(Duration::from_millis(2));
    let mut slowest = Duration::ZERO;
    while !setup.is_finished() {
        let started = Instant::now();
        let _ = watchers.count();
        slowest = slowest.max(started.elapsed());
        std::thread::sleep(Duration::from_millis(1));
    }
    setup.join().unwrap().expect("watch");
    assert!(slowest < Duration::from_millis(200), "the registry was locked for {slowest:?} while a watcher was set up");
    watchers.stop_all();
}

// Reading status must not write to the repository, or each refresh would cause the next one. The index is
// made stale first (the file's timestamp changes, its content does not) so that a status that refreshes the
// index would rewrite it and wake the watcher.
#[test]
fn reading_status_does_not_wake_the_watcher_that_caused_the_read() {
    let repo = Repo::new("loop");
    std::thread::sleep(Duration::from_millis(1100));
    repo.write("a.txt", "one\n");
    let watchers = Watchers::new();
    let (count, notify) = counter();
    watchers.watch("page", &repo.dir, notify).expect("watch");
    settle(&count);
    for _ in 0..5 {
        status(&repo.dir).unwrap();
    }
    std::thread::sleep(Duration::from_millis(2000));
    assert_eq!(count.load(Ordering::SeqCst), 0, "status caused a change message");
    // the control: plain git does rewrite the index here, and the watcher does see that
    Command::new("git").current_dir(&repo.dir).args(["status", "--porcelain"]).output().unwrap();
    wait_until("the control: plain `git status` wakes the watcher", WAIT, || count.load(Ordering::SeqCst) >= 1);
}

#[test]
fn changes_inside_the_git_directory_that_are_not_the_index_head_or_refs_are_ignored() {
    let repo = Repo::new("dotgit");
    let watchers = Watchers::new();
    let (count, notify) = counter();
    watchers.watch("page", &repo.dir, notify).expect("watch");
    settle(&count);
    std::fs::write(repo.dir.join(".git").join("noise.tmp"), "x").unwrap();
    std::fs::create_dir_all(repo.dir.join(".git").join("objects").join("zz")).unwrap();
    std::fs::write(repo.dir.join(".git").join("objects").join("zz").join("obj"), "x").unwrap();
    std::fs::write(repo.dir.join(".git").join("COMMIT_EDITMSG"), "m").unwrap();
    std::thread::sleep(Duration::from_millis(2000));
    assert_eq!(count.load(Ordering::SeqCst), 0, "changes inside .git woke the watcher");
}

#[test]
fn a_stopped_watcher_stays_quiet_and_is_forgotten() {
    let repo = Repo::new("stop");
    let watchers = Watchers::new();
    let (count, notify) = counter();
    let id = watchers.watch("page", &repo.dir, notify).expect("watch");
    settle(&count);
    assert_eq!(watchers.count(), 1);
    assert!(watchers.stop(id));
    assert!(!watchers.stop(id), "stopping twice finds nothing the second time");
    assert_eq!(watchers.count(), 0);
    repo.write("a.txt", "after stop\n");
    std::thread::sleep(Duration::from_millis(2000));
    assert_eq!(count.load(Ordering::SeqCst), 0, "a stopped watcher spoke");
}

#[test]
fn ending_a_pages_watchers_leaves_other_pages_alone() {
    let repo = Repo::new("owner");
    let watchers = Watchers::new();
    let (mine, notify_mine) = counter();
    let (theirs, notify_theirs) = counter();
    watchers.watch("page-1", &repo.dir, notify_mine).unwrap();
    watchers.watch("page-2", &repo.dir, notify_theirs).unwrap();
    settle(&mine);
    theirs.store(0, Ordering::SeqCst);
    watchers.stop_owned_by("nobody");
    assert_eq!(watchers.count(), 2);
    watchers.stop_owned_by("page-1");
    assert_eq!(watchers.count(), 1);
    repo.write("a.txt", "x\n");
    wait_until("the other page's watcher to speak", WAIT, || theirs.load(Ordering::SeqCst) >= 1);
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(mine.load(Ordering::SeqCst), 0, "an ended watcher spoke");
    watchers.stop_all();
    assert_eq!(watchers.count(), 0);
}

#[test]
fn only_a_few_watchers_can_run_at_once_and_a_freed_slot_can_be_used_again() {
    let repo = Repo::new("cap");
    let watchers = Watchers::new();
    let mut ids = Vec::new();
    for _ in 0..MAX_WATCHERS {
        ids.push(watchers.watch("page", &repo.dir, counter().1).expect("watch"));
    }
    let refused = watchers.watch("page", &repo.dir, counter().1);
    assert_eq!(refused, Err(WatchError::TooMany(MAX_WATCHERS)));
    assert!(watchers.stop(ids[0]));
    watchers.watch("page", &repo.dir, counter().1).expect("a freed slot can be used");
}

#[test]
fn watching_something_that_is_not_a_repository_is_an_error_that_says_so() {
    let dir = std::env::temp_dir().join(format!("git-watch-plain-{}", std::process::id()));
    force_remove(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let watchers = Watchers::new();
    let not_repo = watchers.watch("page", &dir, counter().1).unwrap_err();
    let missing = watchers.watch("page", &dir.join("nope"), counter().1).unwrap_err();
    force_remove(&dir);
    assert!(matches!(not_repo, WatchError::Git(GitError::NotARepository(_))), "{not_repo:?}");
    assert!(matches!(missing, WatchError::Git(GitError::NotADirectory(_))), "{missing:?}");
    assert_eq!(watchers.count(), 0, "a refused watch leaves nothing behind");
}
