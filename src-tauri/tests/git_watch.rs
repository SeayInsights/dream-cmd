// Tests of the repository watcher (work order 48833317): real repositories, the operating system's own file
// watching, and a counter standing in for the webview's channel.
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use dream_command_lib::commands::git::{status, GitError};
use dream_command_lib::commands::git_watch::{Notify, WatchError, Watchers, MAX_WATCHERS};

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
    for pair in times.windows(2) {
        let gap = pair[1].duration_since(pair[0]);
        assert!(gap >= Duration::from_millis(450), "two messages {gap:?} apart; the minimum is 500 ms");
    }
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
