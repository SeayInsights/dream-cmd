// Tests of the git status and diff commands (work order 48833317). They drive the functions the Tauri
// commands call, against real repositories made with the git command line in a temporary directory.
use std::path::{Path, PathBuf};
use std::process::Command;

use dream_command_lib::commands::git::{
    diff, diff_trusting, status, status_trusting, DiffArea, FileKind, GitError, MAX_DIFF_BYTES, MAX_FILES,
};

/// A throwaway repository. Its own configuration is local, so the user's global git settings (signing,
/// hooks, line endings) cannot change what a test sees.
struct Repo {
    dir: PathBuf,
}

fn git_in(dir: &Path, args: &[&str]) -> String {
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
    String::from_utf8_lossy(&out.stdout).into_owned()
}

fn force_remove(dir: &Path) {
    // Files under .git are read-only on Windows, which stops remove_dir_all.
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
        let dir = std::env::temp_dir().join(format!("git-test-{}-{tag}", std::process::id()));
        force_remove(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let repo = Repo { dir };
        repo.git(&["init", "-q", "-b", "main"]);
        repo.git(&["config", "user.name", "Test"]);
        repo.git(&["config", "user.email", "test@example.com"]);
        repo.git(&["config", "commit.gpgsign", "false"]);
        repo.git(&["config", "core.autocrlf", "false"]);
        repo
    }

    fn git(&self, args: &[&str]) -> String {
        git_in(&self.dir, args)
    }

    fn write(&self, relative: &str, content: &str) {
        let path = self.dir.join(relative);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(path, content).unwrap();
    }

    fn commit_all(&self, message: &str) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "-q", "-m", message]);
    }

    fn with_one_commit(tag: &str) -> Self {
        let repo = Repo::new(tag);
        repo.write("a.txt", "one\ntwo\nthree\n");
        repo.commit_all("first");
        repo
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        force_remove(&self.dir);
    }
}

fn marker_in(tag: &str) -> PathBuf {
    std::env::temp_dir().join(format!("git-marker-{}-{tag}", std::process::id()))
}

fn slash(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

// ---- status -----------------------------------------------------------------------------------------

#[test]
fn a_clean_repository_has_a_branch_and_no_files() {
    let repo = Repo::with_one_commit("clean");
    let s = status(&repo.dir).expect("status");
    assert_eq!(s.branch.head.as_deref(), Some("main"));
    assert!(!s.branch.detached);
    assert_eq!(s.branch.oid.as_deref().map(str::len), Some(40));
    assert_eq!(s.branch.upstream, None);
    assert_eq!((s.branch.ahead, s.branch.behind), (None, None), "no upstream means no count, not zero");
    assert!(s.files.is_empty());
    assert!(!s.truncated);
    assert!(s.notices.is_empty(), "a plain repository has nothing to be told: {:?}", s.notices);
}

#[test]
fn a_repository_with_no_commit_has_a_branch_but_no_commit_id() {
    let repo = Repo::new("initial");
    let s = status(&repo.dir).expect("status");
    assert_eq!(s.branch.head.as_deref(), Some("main"));
    assert_eq!(s.branch.oid, None, "there is no commit yet, so no id is shown");
}

#[test]
fn an_unstaged_edit_is_a_worktree_change_only() {
    let repo = Repo::with_one_commit("unstaged");
    repo.write("a.txt", "one\nTWO\nthree\n");
    let s = status(&repo.dir).unwrap();
    assert_eq!(s.files.len(), 1);
    let f = &s.files[0];
    assert_eq!(f.path, "a.txt");
    assert_eq!((f.index.as_deref(), f.worktree.as_deref()), (None, Some("M")));
    assert_eq!(f.kind, FileKind::Ordinary);
}

#[test]
fn a_staged_new_file_and_a_file_changed_after_staging_are_told_apart() {
    let repo = Repo::with_one_commit("staged");
    repo.write("new.txt", "x\n");
    repo.git(&["add", "new.txt"]);
    repo.write("a.txt", "one\nTWO\nthree\n");
    repo.git(&["add", "a.txt"]);
    repo.write("a.txt", "one\nTWO\nTHREE\n");
    let s = status(&repo.dir).unwrap();
    let new = s.files.iter().find(|f| f.path == "new.txt").unwrap();
    assert_eq!((new.index.as_deref(), new.worktree.as_deref()), (Some("A"), None));
    let a = s.files.iter().find(|f| f.path == "a.txt").unwrap();
    assert_eq!((a.index.as_deref(), a.worktree.as_deref()), (Some("M"), Some("M")), "changed in both places");
}

#[test]
fn a_deleted_file_is_a_worktree_deletion() {
    let repo = Repo::with_one_commit("deleted");
    std::fs::remove_file(repo.dir.join("a.txt")).unwrap();
    let s = status(&repo.dir).unwrap();
    assert_eq!((s.files[0].index.as_deref(), s.files[0].worktree.as_deref()), (None, Some("D")));
}

#[test]
fn untracked_files_are_listed_one_by_one_even_inside_a_new_directory() {
    let repo = Repo::with_one_commit("untracked");
    repo.write("dir/one.txt", "1\n");
    repo.write("dir/sub/two.txt", "2\n");
    let s = status(&repo.dir).unwrap();
    let mut paths: Vec<&str> = s.files.iter().map(|f| f.path.as_str()).collect();
    paths.sort();
    assert_eq!(paths, ["dir/one.txt", "dir/sub/two.txt"]);
    assert!(s.files.iter().all(|f| f.kind == FileKind::Untracked && f.index.is_none() && f.worktree.is_none()));
}

#[test]
fn an_ignored_file_is_not_listed() {
    let repo = Repo::with_one_commit("ignored");
    repo.write(".gitignore", "secret.txt\n");
    repo.write("secret.txt", "s\n");
    let s = status(&repo.dir).unwrap();
    assert!(s.files.iter().all(|f| f.path != "secret.txt"), "{:?}", s.files);
}

#[test]
fn a_staged_rename_carries_the_old_name() {
    let repo = Repo::with_one_commit("rename");
    repo.git(&["mv", "a.txt", "b.txt"]);
    let s = status(&repo.dir).unwrap();
    assert_eq!(s.files.len(), 1);
    let f = &s.files[0];
    assert_eq!(f.kind, FileKind::Renamed);
    assert_eq!((f.path.as_str(), f.orig_path.as_deref()), ("b.txt", Some("a.txt")));
    assert_eq!(f.index.as_deref(), Some("R"));
}

#[test]
fn a_merge_conflict_is_reported_as_unmerged() {
    let repo = Repo::with_one_commit("conflict");
    repo.git(&["checkout", "-q", "-b", "other"]);
    repo.write("a.txt", "one\nother\nthree\n");
    repo.commit_all("other");
    repo.git(&["checkout", "-q", "main"]);
    repo.write("a.txt", "one\nmain\nthree\n");
    repo.commit_all("main");
    let merge = Command::new("git").current_dir(&repo.dir).args(["merge", "other"]).output().unwrap();
    assert!(!merge.status.success(), "the merge must conflict for this test to mean anything");
    let s = status(&repo.dir).unwrap();
    let f = s.files.iter().find(|f| f.path == "a.txt").unwrap();
    assert_eq!(f.kind, FileKind::Unmerged);
    assert_eq!((f.index.as_deref(), f.worktree.as_deref()), (Some("U"), Some("U")));
}

#[test]
fn names_with_spaces_and_non_ascii_characters_come_back_exactly() {
    let repo = Repo::with_one_commit("names");
    repo.write("with space.txt", "x\n");
    repo.write("café ünï.txt", "y\n");
    let s = status(&repo.dir).unwrap();
    let mut paths: Vec<&str> = s.files.iter().map(|f| f.path.as_str()).collect();
    paths.sort();
    assert_eq!(paths, ["café ünï.txt", "with space.txt"]);
    assert!(s.notices.is_empty(), "names that are valid text need no notice: {:?}", s.notices);
}

// A name that is not valid text cannot be shown exactly: it is listed with replacement characters, and asking for
// its diff cannot name it. The list has to say so, or it shows a file that is not quite the file.
// Not on macOS: its file system (APFS) refuses a name that is not valid UTF-8 ("Illegal byte sequence"), so the situation this
// tests cannot arise there.
#[cfg(all(unix, not(target_os = "macos")))]
#[test]
fn a_file_name_that_is_not_valid_text_is_listed_approximately_and_says_so() {
    use std::os::unix::ffi::OsStrExt;
    let repo = Repo::with_one_commit("nonutf8");
    std::fs::write(repo.dir.join(std::ffi::OsStr::from_bytes(b"bad\xff.txt")), "x\n").unwrap();
    let s = status(&repo.dir).unwrap();
    assert!(s.files.iter().any(|f| f.path.contains('\u{FFFD}')), "{:?}", s.files);
    assert!(s.notices.iter().any(|n| n.contains("not valid text")), "{:?}", s.notices);
}

#[test]
fn a_detached_head_has_no_branch_name() {
    let repo = Repo::with_one_commit("detached");
    repo.git(&["checkout", "-q", "--detach"]);
    let s = status(&repo.dir).unwrap();
    assert!(s.branch.detached);
    assert_eq!(s.branch.head, None, "a detached head is not named after a branch");
    assert_eq!(s.branch.oid.as_deref().map(str::len), Some(40));
}

#[test]
fn ahead_and_behind_counts_come_from_the_upstream() {
    let repo = Repo::with_one_commit("upstream");
    let remote = std::env::temp_dir().join(format!("git-remote-{}-upstream.git", std::process::id()));
    force_remove(&remote);
    std::fs::create_dir_all(&remote).unwrap();
    git_in(&remote, &["init", "-q", "--bare", "-b", "main"]);
    repo.git(&["remote", "add", "origin", &slash(&remote)]);
    repo.git(&["push", "-q", "-u", "origin", "main"]);

    // one commit here that the remote lacks, and one on the remote that is not here
    repo.write("local.txt", "l\n");
    repo.commit_all("local");
    let other = std::env::temp_dir().join(format!("git-other-{}-upstream", std::process::id()));
    force_remove(&other);
    git_in(&std::env::temp_dir(), &["clone", "-q", &slash(&remote), &slash(&other)]);
    git_in(&other, &["config", "commit.gpgsign", "false"]);
    std::fs::write(other.join("remote.txt"), "r\n").unwrap();
    git_in(&other, &["add", "-A"]);
    git_in(&other, &["commit", "-q", "-m", "remote"]);
    git_in(&other, &["push", "-q", "origin", "main"]);
    repo.git(&["fetch", "-q"]);

    let s = status(&repo.dir).unwrap();
    assert_eq!(s.branch.upstream.as_deref(), Some("origin/main"));
    assert_eq!((s.branch.ahead, s.branch.behind), (Some(1), Some(1)));
    force_remove(&remote);
    force_remove(&other);
}

#[test]
fn a_directory_that_is_not_a_repository_is_an_error_that_says_so() {
    let dir = std::env::temp_dir().join(format!("git-plain-{}", std::process::id()));
    force_remove(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let err = status(&dir).unwrap_err();
    force_remove(&dir);
    assert!(matches!(err, GitError::NotARepository(_)), "{err:?}");
    assert!(err.to_string().contains("not a git repository"), "{err}");
}

#[test]
fn a_path_that_is_not_a_directory_is_refused_before_git_runs() {
    let file = std::env::temp_dir().join(format!("git-file-{}.txt", std::process::id()));
    std::fs::write(&file, "x").unwrap();
    let missing = std::env::temp_dir().join(format!("git-missing-{}", std::process::id()));
    let a = status(&file).unwrap_err();
    let b = status(&missing).unwrap_err();
    std::fs::remove_file(&file).ok();
    assert!(matches!(a, GitError::NotADirectory(_)), "{a:?}");
    assert!(matches!(b, GitError::NotADirectory(_)), "{b:?}");
}

#[test]
fn a_very_large_change_list_is_cut_and_says_how_much_was_left_out() {
    let repo = Repo::with_one_commit("many");
    for i in 0..(MAX_FILES + 100) {
        repo.write(&format!("many/f{i:05}.txt"), "x");
    }
    let s = status(&repo.dir).unwrap();
    assert_eq!(s.files.len(), MAX_FILES);
    assert!(s.truncated);
    assert_eq!(s.total, MAX_FILES + 100, "the count of everything git reported, not just what is shown");
}

// A repository can name a program in its own configuration, which git runs while computing status. Opening a
// repository must not run it.
#[test]
fn status_does_not_run_a_program_named_in_the_repositorys_own_configuration() {
    let repo = Repo::with_one_commit("fsmonitor");
    let marker = marker_in("fsmonitor");
    std::fs::remove_file(&marker).ok();
    repo.git(&["config", "core.fsmonitor", &format!("touch '{}'", slash(&marker))]);

    // the control: plain git does run it, so this test can fail for the reason it names
    let _ = Command::new("git").current_dir(&repo.dir).args(["status", "--porcelain"]).output().unwrap();
    assert!(marker.exists(), "the control: plain `git status` must run the configured program");
    std::fs::remove_file(&marker).unwrap();

    status(&repo.dir).unwrap();
    let ran = marker.exists();
    std::fs::remove_file(&marker).ok();
    assert!(!ran, "status ran a program named in the repository's configuration");
}

// A repository's configuration can name a filter program that git runs whenever it compares a file with the
// index. Opening a repository in the panel must not run it, and must still show the true status.
fn repo_with_a_spying_filter(tag: &str, driver: &str, variable: &str) -> (Repo, PathBuf) {
    let repo = Repo::with_one_commit(tag);
    let marker = marker_in(tag);
    std::fs::remove_file(&marker).ok();
    repo.write(".gitattributes", &format!("*.txt filter={driver}\n"));
    repo.git(&["config", &format!("filter.{driver}.{variable}"), &format!("touch '{}'; cat", slash(&marker))]);
    repo.write("a.txt", "one\nTWO\nthree\n"); // changed, so git has to read it through its filter to compare
    // the control: plain git does run the program, so the check below can fail for the reason it names
    let _ = Command::new("git").current_dir(&repo.dir).args(["status", "--porcelain"]).output().unwrap();
    assert!(marker.exists(), "the control: plain `git status` must run the configured filter");
    std::fs::remove_file(&marker).unwrap();
    (repo, marker)
}

#[test]
fn status_and_diff_do_not_run_a_filter_program_named_in_the_repositorys_configuration() {
    let (repo, marker) = repo_with_a_spying_filter("filter-clean", "spy", "clean");
    let s = status(&repo.dir).unwrap();
    let d = diff(&repo.dir, "a.txt", DiffArea::Unstaged).unwrap();
    let ran = marker.exists();
    std::fs::remove_file(&marker).ok();
    assert!(!ran, "a filter program named in the repository's configuration ran");
    // the status is still the true one: the edited file, and the .gitattributes file the test added
    let edited = s.files.iter().find(|f| f.path == "a.txt").expect("the edited file is listed");
    assert_eq!(edited.worktree.as_deref(), Some("M"));
    assert!(s.files.iter().any(|f| f.path == ".gitattributes" && f.kind == FileKind::Untracked), "{:?}", s.files);
    assert!(d.text.contains("+TWO"), "{}", d.text);
}

#[test]
fn a_filter_named_with_a_dot_is_not_run_either() {
    let (repo, marker) = repo_with_a_spying_filter("filter-dotted", "my.spy", "clean");
    status(&repo.dir).unwrap();
    diff(&repo.dir, "a.txt", DiffArea::Unstaged).unwrap();
    let ran = marker.exists();
    std::fs::remove_file(&marker).ok();
    assert!(!ran, "a filter whose name contains a dot ran");
}

// The filters are read from a list that is cut at a size limit. A filter defined after the cut would be missed
// and would run, so a list that was cut means the repository is not opened.
#[test]
fn a_configuration_too_large_to_read_in_full_refuses_the_repository_instead_of_missing_a_filter() {
    let repo = Repo::with_one_commit("bigconfig");
    let marker = marker_in("bigconfig");
    std::fs::remove_file(&marker).ok();
    repo.write(".gitattributes", "*.txt filter=spy\n");
    let mut config = std::fs::read_to_string(repo.dir.join(".git").join("config")).unwrap();
    // a filter whose command alone is over the 1 MiB limit, then the one that matters
    config.push_str(&format!("[filter \"big\"]\n\tclean = {}\n", "x".repeat(1_200_000)));
    config.push_str(&format!("[filter \"spy\"]\n\tclean = touch '{}'; cat\n", slash(&marker)));
    std::fs::write(repo.dir.join(".git").join("config"), config).unwrap();
    repo.write("a.txt", "one\nTWO\nthree\n");

    // the control: plain git runs the filter that comes after the long one
    let _ = Command::new("git").current_dir(&repo.dir).args(["status", "--porcelain"]).output().unwrap();
    assert!(marker.exists(), "the control: plain `git status` must run the filter defined after the long one");
    std::fs::remove_file(&marker).unwrap();

    let result = status(&repo.dir);
    let diffed = diff(&repo.dir, "a.txt", DiffArea::Unstaged);
    let ran = marker.exists();
    std::fs::remove_file(&marker).ok();
    assert!(!ran, "a filter defined after the size limit ran");
    assert!(matches!(result, Err(GitError::Failed(_))), "a configuration that could not be read in full must refuse the repository: {result:?}");
    assert!(matches!(diffed, Err(GitError::Failed(_))), "{diffed:?}");
}

// The same, with the configuration only a few bytes over the limit. Git has then written everything and exited
// successfully by the time the reader stops, so the exit code alone does not show that the list was cut; only
// the reader's own report does. (Far over the limit, git is still writing and is ended, which the exit code
// shows, as in the test above.)
#[test]
fn a_configuration_only_just_over_the_limit_is_refused_too() {
    let repo = Repo::with_one_commit("justoverconfig");
    let marker = marker_in("justoverconfig");
    std::fs::remove_file(&marker).ok();
    repo.write(".gitattributes", "*.txt filter=spy\n");
    // `git config --get-regexp -z` prints "filter.big.clean\n<value>\0" and then the next entry; the limit is
    // 1 MiB. Size the first value so the limit falls inside the second entry's key: the key is cut, the second
    // filter is not named, and the output is about a hundred bytes over the limit.
    let limit = 1024 * 1024;
    let header = "filter.big.clean\n".len() + 1; // the key, the newline and the NUL after the value
    let value = limit - header - 5;
    let mut config = std::fs::read_to_string(repo.dir.join(".git").join("config")).unwrap();
    config.push_str(&format!("[filter \"big\"]\n\tclean = {}\n", "x".repeat(value)));
    config.push_str(&format!("[filter \"spy\"]\n\tclean = touch '{}'; cat\n", slash(&marker)));
    std::fs::write(repo.dir.join(".git").join("config"), config).unwrap();
    repo.write("a.txt", "one\nTWO\nthree\n");

    let _ = Command::new("git").current_dir(&repo.dir).args(["status", "--porcelain"]).output().unwrap();
    assert!(marker.exists(), "the control: plain `git status` must run the filter defined after the long one");
    std::fs::remove_file(&marker).unwrap();

    let result = status(&repo.dir);
    let diffed = diff(&repo.dir, "a.txt", DiffArea::Unstaged);
    let ran = marker.exists();
    std::fs::remove_file(&marker).ok();
    assert!(!ran, "a filter defined after the size limit ran");
    assert!(matches!(result, Err(GitError::Failed(_))), "{result:?}");
    assert!(matches!(diffed, Err(GitError::Failed(_))), "{diffed:?}");
}

// A filter whose name has an `=` in it cannot be passed to git as `-c filter.<name>.clean=`, so it cannot be
// switched off. The repository is refused rather than opened with that filter active.
#[test]
fn a_filter_whose_name_cannot_be_overridden_refuses_the_repository() {
    let repo = Repo::with_one_commit("equalsname");
    let marker = marker_in("equalsname");
    std::fs::remove_file(&marker).ok();
    repo.write(".gitattributes", "*.txt filter=a=b\n");
    let mut config = std::fs::read_to_string(repo.dir.join(".git").join("config")).unwrap();
    config.push_str(&format!("[filter \"a=b\"]\n\tclean = touch '{}'; cat\n", slash(&marker)));
    std::fs::write(repo.dir.join(".git").join("config"), config).unwrap();
    repo.write("a.txt", "one\nTWO\nthree\n");

    let result = status(&repo.dir);
    let diffed = diff(&repo.dir, "a.txt", DiffArea::Unstaged);
    let ran = marker.exists();
    std::fs::remove_file(&marker).ok();
    assert!(!ran, "a filter that could not be overridden ran");
    for outcome in [result.map(|s| s.total), diffed.map(|d| d.text.len())] {
        match outcome {
            Err(GitError::Failed(why)) => assert!(why.contains("cannot be overridden"), "{why}"),
            other => panic!("the repository must be refused, got {other:?}"),
        }
    }
}

#[test]
fn a_long_running_process_filter_is_not_started() {
    let (repo, marker) = repo_with_a_spying_filter("filter-process", "spy", "process");
    status(&repo.dir).unwrap();
    let ran = marker.exists();
    std::fs::remove_file(&marker).ok();
    assert!(!ran, "a process filter named in the repository's configuration was started");
}

#[test]
fn a_filter_marked_required_does_not_make_status_fail_or_run() {
    let (repo, marker) = repo_with_a_spying_filter("filter-required", "spy", "clean");
    repo.git(&["config", "filter.spy.required", "true"]);
    let s = status(&repo.dir).expect("a required filter that is overridden must not fail the status");
    let ran = marker.exists();
    std::fs::remove_file(&marker).ok();
    assert!(!ran);
    assert!(s.files.iter().any(|f| f.path == "a.txt" && f.worktree.as_deref() == Some("M")), "{:?}", s.files);
}

// Switching a filter off has a cost: a file that a content-changing filter (git-lfs, keyword expansion) governs
// is compared raw, so git would call it unchanged and the panel does not. The response has to say so.
#[test]
fn a_filter_that_changes_content_is_not_run_and_the_response_says_so() {
    let repo = Repo::new("filter-kw");
    repo.write(".gitattributes", "*.txt filter=kw\n");
    repo.git(&["config", "filter.kw.clean", "sed 's/@ID:[a-z]*@/@ID@/'"]);
    // The working copy holds the expanded keyword; the clean filter turns it back into "@ID@" for the index.
    repo.write("a.txt", "title @ID:abc@\n");
    repo.commit_all("first");
    // Same content, newer timestamp, same size: git has to hash the file, through its filter, to be sure.
    std::thread::sleep(std::time::Duration::from_millis(1100));
    repo.write("a.txt", "title @ID:abc@\n");

    // The panel first (it writes nothing), then the control: plain git refreshes the index as it goes.
    let s = status(&repo.dir).unwrap();
    let d = diff(&repo.dir, "a.txt", DiffArea::Unstaged).unwrap();
    let plain = Command::new("git").current_dir(&repo.dir).args(["status", "--porcelain"]).output().unwrap();
    assert!(plain.stdout.is_empty(), "the control: git, running the filter, must see no change: {}", String::from_utf8_lossy(&plain.stdout));

    assert!(s.files.iter().any(|f| f.path == "a.txt" && f.worktree.as_deref() == Some("M")), "{:?}", s.files);
    let told = s.notices.join(" | ");
    assert!(told.contains("kw"), "the notice must name the filter: {told}");
    assert!(told.contains("may be listed as modified"), "{told}");
    assert!(d.notices.join(" | ").contains("kw"), "the diff says it too: {:?}", d.notices);
}

// A filter nothing here uses (git-lfs set up globally, for one) changes nothing about what is shown, so no
// notice is made of it.
#[test]
fn a_filter_that_governs_no_listed_file_is_not_mentioned() {
    let repo = Repo::with_one_commit("filter-unused");
    repo.git(&["config", "filter.unused.clean", "cat"]);
    repo.write("a.txt", "one\nTWO\nthree\n");
    let s = status(&repo.dir).unwrap();
    assert!(s.files.iter().any(|f| f.path == "a.txt"));
    assert!(s.notices.is_empty(), "{:?}", s.notices);
}

#[test]
fn the_untracked_diff_does_not_run_a_filter_program_either() {
    let repo = Repo::with_one_commit("untracked-filter");
    let marker = marker_in("untracked-filter");
    std::fs::remove_file(&marker).ok();
    repo.write(".gitattributes", "*.dat filter=spy\n");
    repo.commit_all("attributes");
    repo.git(&["config", "filter.spy.clean", &format!("touch '{}'; cat", slash(&marker))]);
    repo.write("x.dat", "hello\n");
    let null = if cfg!(windows) { "NUL" } else { "/dev/null" };
    // the control: plain `git diff --no-index` runs the clean filter on the file
    let _ = Command::new("git").current_dir(&repo.dir).args(["diff", "--no-index", "--", null, "x.dat"]).output().unwrap();
    assert!(marker.exists(), "the control: plain `git diff --no-index` must run the configured filter");
    std::fs::remove_file(&marker).unwrap();

    let d = diff(&repo.dir, "x.dat", DiffArea::Untracked).unwrap();
    let ran = marker.exists();
    std::fs::remove_file(&marker).ok();
    assert!(!ran, "the untracked diff ran a filter program named in the repository's configuration");
    assert!(d.text.contains("+hello"), "{}", d.text);
}

// A submodule has a configuration of its own, which git reads when it looks inside the submodule for changes.
// The panel does not look inside submodules, says so, and so does not run what they name.
#[test]
fn a_filter_named_only_in_a_submodules_own_configuration_is_not_run() {
    let origin = Repo::with_one_commit("subfilter-origin");
    let sup = Repo::with_one_commit("subfilter-super");
    // no line-ending conversion, so the submodule's files have exactly the sizes the test assumes
    git_in(&sup.dir, &["-c", "core.autocrlf=false", "-c", "protocol.file.allow=always", "submodule", "add", "-q", &slash(&origin.dir), "sub"]);
    git_in(&sup.dir, &["commit", "-q", "-m", "add the submodule"]);
    let sub = sup.dir.join("sub");
    let marker = marker_in("subfilter");
    std::fs::remove_file(&marker).ok();
    git_in(&sub, &["config", "filter.spy.clean", &format!("touch '{}'; cat", slash(&marker))]);
    std::fs::write(sub.join(".gitattributes"), "*.txt filter=spy\n").unwrap();
    std::fs::write(sub.join("a.txt"), "one\nTWO\nthree\n").unwrap(); // dirty, and the same size, so git has to hash it

    // the control: plain git, looking inside the submodule, runs its filter
    let _ = Command::new("git").current_dir(&sup.dir).args(["status", "--porcelain"]).output().unwrap();
    assert!(marker.exists(), "the control: plain `git status` must run the submodule's filter");
    std::fs::remove_file(&marker).unwrap();

    let s = status(&sup.dir).unwrap();
    let diffed = diff(&sup.dir, "sub", DiffArea::Unstaged);
    let ran = marker.exists();
    std::fs::remove_file(&marker).ok();
    assert!(!ran, "a filter named in a submodule's own configuration ran");
    let d = diffed.expect("the diff of a submodule path");
    assert!(s.notices.iter().any(|n| n.contains("submodule")), "the response must say submodules are not looked into: {:?}", s.notices);
    assert!(d.notices.iter().any(|n| n.contains("submodule")), "so must the diff: {:?}", d.notices);
}

// A repository added with `git add` is recorded as a gitlink with no .gitmodules entry; git looks inside it just
// as it does a submodule, and the panel does not, so the same notice is due.
#[test]
fn a_nested_repository_that_is_not_a_registered_submodule_gets_the_same_notice() {
    let repo = Repo::with_one_commit("nested");
    let nested = repo.dir.join("emb");
    std::fs::create_dir_all(&nested).unwrap();
    git_in(&nested, &["init", "-q", "-b", "main"]);
    std::fs::write(nested.join("f.txt"), "one\n").unwrap();
    git_in(&nested, &["add", "-A"]);
    git_in(&nested, &["-c", "commit.gpgsign=false", "commit", "-q", "-m", "inner"]);
    git_in(&repo.dir, &["add", "emb"]);
    git_in(&repo.dir, &["commit", "-q", "-m", "embedded"]);
    assert!(!repo.dir.join(".gitmodules").exists(), "the test needs a repository with no .gitmodules");
    std::fs::write(nested.join("f.txt"), "two\n").unwrap();

    let s = status(&repo.dir).unwrap();
    assert!(s.notices.iter().any(|n| n.contains("submodule")), "{:?}", s.notices);
    let d = diff(&repo.dir, "emb", DiffArea::Unstaged).unwrap();
    assert!(d.notices.iter().any(|n| n.contains("submodule")), "{:?}", d.notices);
}

// The notice names a filter that governs ANY listed file, however many are listed and wherever in the list it is.
#[test]
fn the_filter_notice_looks_at_every_listed_file_not_only_the_first_few() {
    let repo = Repo::new("notice-many");
    repo.write(".gitattributes", "*.dat filter=kw\n");
    repo.git(&["config", "filter.kw.clean", "cat"]);
    repo.write("a.txt", "x\n");
    repo.commit_all("first");
    // 150 files nothing governs, then one that the filter governs and that sorts last: in the second chunk of 100
    for i in 0..150 {
        repo.write(&format!("f{i:03}.txt"), "x\n");
    }
    repo.write("zz.dat", "y\n");
    let s = status(&repo.dir).unwrap();
    assert!(s.files.len() > 100, "the test needs more than one chunk of files: {}", s.files.len());
    assert!(s.notices.join(" | ").contains("kw"), "{:?}", s.notices);
}

#[test]
fn the_filter_notice_is_made_even_when_the_governed_file_is_not_the_first_listed() {
    let repo = Repo::new("notice-second");
    repo.write(".gitattributes", "*.dat filter=kw\n");
    repo.git(&["config", "filter.kw.clean", "cat"]);
    repo.write("a.txt", "x\n");
    repo.commit_all("first");
    repo.write("b.txt", "y\n");
    repo.write("c.dat", "z\n");
    let s = status(&repo.dir).unwrap();
    assert_eq!(s.files.first().map(|f| f.path.as_str()), Some("b.txt"), "{:?}", s.files);
    assert!(s.notices.join(" | ").contains("kw"), "{:?}", s.notices);
}

// On Unix a backslash is an ordinary character in a file name; only Windows treats it as a separator, and git
// prints forward slashes there anyway. A name must come back as it is.
#[cfg(unix)]
#[test]
fn a_file_name_with_a_backslash_comes_back_as_it_is_and_can_be_diffed() {
    let repo = Repo::with_one_commit("backslash");
    repo.write("a\\b.txt", "x\n");
    let s = status(&repo.dir).unwrap();
    assert_eq!(s.files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), ["a\\b.txt"]);
    let d = diff(&repo.dir, "a\\b.txt", DiffArea::Untracked).unwrap();
    assert!(d.text.contains("+x"), "{}", d.text);
}

// Plain `git status` refreshes the index when a file's timestamp changed without its content, which rewrites
// .git/index. A panel that refreshes on file changes must not cause file changes of its own.
#[test]
fn status_does_not_write_to_the_repository() {
    let repo = Repo::with_one_commit("readonly");
    let index = repo.dir.join(".git").join("index");
    // change the file's timestamp but not its content, so a refreshing status would rewrite the index
    std::thread::sleep(std::time::Duration::from_millis(1100));
    repo.write("a.txt", "one\ntwo\nthree\n");
    let before = std::fs::read(&index).unwrap();
    status(&repo.dir).unwrap();
    assert_eq!(std::fs::read(&index).unwrap(), before, "status changed .git/index");
    // the control: plain git does rewrite it, so the check above could have failed
    let _ = Command::new("git").current_dir(&repo.dir).args(["status", "--porcelain"]).output().unwrap();
    assert_ne!(std::fs::read(&index).unwrap(), before, "the control: plain `git status` must refresh the index");
}

// ---- diff -------------------------------------------------------------------------------------------

#[test]
fn an_unstaged_diff_shows_the_working_tree_change() {
    let repo = Repo::with_one_commit("diff-unstaged");
    repo.write("a.txt", "one\nTWO\nthree\n");
    let d = diff(&repo.dir, "a.txt", DiffArea::Unstaged).unwrap();
    assert!(d.text.starts_with("diff --git a/a.txt b/a.txt"), "{}", d.text);
    assert!(d.text.contains("-two") && d.text.contains("+TWO"), "{}", d.text);
    assert!(!d.truncated && !d.binary);
}

#[test]
fn staged_and_unstaged_diffs_each_show_only_their_own_change() {
    let repo = Repo::with_one_commit("diff-both");
    repo.write("a.txt", "one\nTWO\nthree\n");
    repo.git(&["add", "a.txt"]);
    repo.write("a.txt", "one\nTWO\nTHREE\n");
    let staged = diff(&repo.dir, "a.txt", DiffArea::Staged).unwrap();
    let unstaged = diff(&repo.dir, "a.txt", DiffArea::Unstaged).unwrap();
    assert!(staged.text.contains("+TWO") && !staged.text.contains("+THREE"), "{}", staged.text);
    assert!(unstaged.text.contains("+THREE") && !unstaged.text.contains("+TWO"), "{}", unstaged.text);
}

#[test]
fn an_untracked_file_is_shown_as_a_new_file() {
    let repo = Repo::with_one_commit("diff-untracked");
    repo.write("n.txt", "hello\n");
    let d = diff(&repo.dir, "n.txt", DiffArea::Untracked).unwrap();
    assert!(d.text.contains("new file mode"), "{}", d.text);
    assert!(d.text.contains("+hello"), "{}", d.text);
}

#[test]
fn the_untracked_diff_will_not_read_files_that_are_not_untracked_files_of_this_repository() {
    let repo = Repo::with_one_commit("diff-refuse");
    // a file next to the repository, with a secret in it
    let outside = repo.dir.with_file_name(format!("{}-outside.txt", repo.dir.file_name().unwrap().to_string_lossy()));
    std::fs::write(&outside, "SECRET\n").unwrap();
    repo.write(".gitignore", "ignored.txt\n");
    repo.write("ignored.txt", "SECRET\n");

    let outside_name = format!("../{}", outside.file_name().unwrap().to_string_lossy());
    let cases = [
        ("a parent directory", outside_name.as_str()),
        ("an absolute path", &slash(&outside)),
        ("an ignored file", "ignored.txt"),
        ("a tracked file", "a.txt"),
        ("a file that does not exist", "nope.txt"),
        ("an empty path", ""),
    ];
    for (what, path) in cases {
        let result = diff(&repo.dir, path, DiffArea::Untracked);
        match &result {
            Err(GitError::PathRefused(_)) => {}
            other => panic!("{what} must be refused, got {other:?}"),
        }
    }
    std::fs::remove_file(&outside).ok();
}

#[test]
fn every_diff_area_refuses_a_path_that_leaves_the_repository() {
    let repo = Repo::with_one_commit("diff-escape");
    for area in [DiffArea::Staged, DiffArea::Unstaged, DiffArea::Untracked] {
        for path in ["../x", "a/../../x", "/etc/passwd", "C:/Windows/win.ini", "a\0b"] {
            assert!(matches!(diff(&repo.dir, path, area), Err(GitError::PathRefused(_))), "{area:?} {path:?}");
        }
    }
}

#[test]
fn a_path_is_a_file_name_not_a_pattern() {
    let repo = Repo::with_one_commit("diff-literal");
    repo.write("b.txt", "b\n");
    repo.commit_all("b");
    repo.write("a.txt", "one\nTWO\nthree\n");
    repo.write("b.txt", "B\n");
    let d = diff(&repo.dir, "*.txt", DiffArea::Unstaged).unwrap();
    assert!(d.text.is_empty(), "a glob must not match files: {}", d.text);
}

#[test]
fn a_path_that_looks_like_an_option_is_not_taken_as_one() {
    let repo = Repo::with_one_commit("diff-option");
    let marker = marker_in("option");
    std::fs::remove_file(&marker).ok();
    repo.write("a.txt", "one\nTWO\nthree\n");
    let path = format!("--output={}", slash(&marker));
    let d = diff(&repo.dir, &path, DiffArea::Unstaged).unwrap();
    let wrote = marker.exists();
    std::fs::remove_file(&marker).ok();
    assert!(!wrote, "the path was taken as an option and git wrote a file");
    assert!(d.text.is_empty());
}

#[test]
fn diff_does_not_run_an_external_diff_program_named_in_the_repositorys_configuration() {
    let repo = Repo::with_one_commit("diff-external");
    let marker = marker_in("external");
    std::fs::remove_file(&marker).ok();
    repo.git(&["config", "diff.external", &format!("touch '{}'", slash(&marker))]);
    repo.write("a.txt", "one\nTWO\nthree\n");

    let _ = Command::new("git").current_dir(&repo.dir).args(["diff", "--", "a.txt"]).output().unwrap();
    assert!(marker.exists(), "the control: plain `git diff` must run the configured program");
    std::fs::remove_file(&marker).unwrap();

    diff(&repo.dir, "a.txt", DiffArea::Unstaged).unwrap();
    let ran = marker.exists();
    std::fs::remove_file(&marker).ok();
    assert!(!ran, "diff ran a program named in the repository's configuration");
}

/// Runs plain `git` (no protections) in the repository, as the control that git would have run the program.
fn plain_git(repo: &Repo, args: &[&str]) {
    let _ = Command::new("git").current_dir(&repo.dir).args(args).env("GIT_TERMINAL_PROMPT", "0").output().unwrap();
}

#[test]
fn diff_does_not_run_a_textconv_program_named_in_the_repositorys_configuration() {
    let repo = Repo::with_one_commit("diff-textconv");
    let marker = marker_in("textconv");
    std::fs::remove_file(&marker).ok();
    repo.git(&["config", "diff.x.textconv", &format!("touch '{}'; cat", slash(&marker))]);
    repo.write(".gitattributes", "*.txt diff=x\n");
    repo.commit_all("attributes");
    // one change staged and a further one in the working tree, so that both sides of the diff have something to convert
    repo.write("a.txt", "one\nTWO\nthree\n");
    repo.git(&["add", "a.txt"]);
    repo.write("a.txt", "one\nTWO\nTHREE\n");

    plain_git(&repo, &["diff", "--", "a.txt"]);
    assert!(marker.exists(), "the control: plain `git diff` must run the configured textconv program");
    std::fs::remove_file(&marker).unwrap();

    for area in [DiffArea::Unstaged, DiffArea::Staged] {
        diff(&repo.dir, "a.txt", area).unwrap();
        let ran = marker.exists();
        std::fs::remove_file(&marker).ok();
        assert!(!ran, "{area:?} diff ran a textconv program named in the repository's configuration");
    }
}

#[test]
fn status_and_diff_run_nothing_for_a_configuration_key_that_names_a_program() {
    // Each key below makes git run a program the repository names, in some command. The ones git runs for `status` and
    // `diff` are checked with a control that plain git runs them; the others are checked as well, for the day a change
    // to how git is started makes them reachable (a pager needs a terminal, a network helper needs a remote).
    let repo = Repo::with_one_commit("unlisted-keys");
    let marker_for = |name: &str| {
        let marker = marker_in(&format!("key-{name}"));
        std::fs::remove_file(&marker).ok();
        marker
    };
    let spy = |marker: &Path| format!("touch '{}'", slash(marker));

    let driver = marker_for("driver");
    let pager = marker_for("pager");
    let ssh = marker_for("ssh");
    let editor = marker_for("editor");
    let smudge = marker_for("smudge");
    let included = marker_for("included");
    repo.git(&["config", "diff.drv.command", &spy(&driver)]);
    repo.git(&["config", "core.pager", &spy(&pager)]);
    repo.git(&["config", "core.sshCommand", &spy(&ssh)]);
    repo.git(&["config", "core.editor", &spy(&editor)]);
    repo.git(&["config", "filter.sm.smudge", &format!("{}; cat", spy(&smudge))]);
    // a filter that arrives through an included file, where a search of the repository's own config would not look
    let included_config = repo.dir.join(".git").join("extra-config");
    std::fs::write(&included_config, format!("[filter \"inc\"]\n\tclean = {} ; cat\n", spy(&included))).unwrap();
    repo.git(&["config", "include.path", &slash(&included_config)]);
    repo.write(".gitattributes", "a.txt diff=drv filter=sm\nb.txt filter=inc\n");
    repo.write("b.txt", "bbbb\n");
    repo.commit_all("attributes");
    repo.write("a.txt", "one\nTWO\nthree\n");
    repo.git(&["add", "a.txt"]);
    repo.write("a.txt", "one\nTWO\nTHREE\n");
    // a same-size edit, which makes git look at the content and so run a clean filter
    repo.write("b.txt", "cccc\n");
    repo.write("new.txt", "new\n");

    plain_git(&repo, &["diff", "--", "a.txt"]);
    assert!(driver.exists(), "the control: plain `git diff` must run diff.<driver>.command");
    plain_git(&repo, &["checkout", "--", "a.txt"]);
    assert!(smudge.exists(), "the control: git must run a smudge filter when it writes a file");
    repo.write("a.txt", "one\nTWO\nTHREE\n");
    plain_git(&repo, &["status", "--porcelain"]);
    assert!(included.exists(), "the control: plain `git status` must run a clean filter that comes from an included file");
    for marker in [&driver, &smudge, &included] {
        std::fs::remove_file(marker).unwrap();
    }

    status(&repo.dir).unwrap();
    for (path, area) in [("a.txt", DiffArea::Unstaged), ("a.txt", DiffArea::Staged), ("b.txt", DiffArea::Unstaged), ("new.txt", DiffArea::Untracked)] {
        diff(&repo.dir, path, area).unwrap();
    }
    let named = [("diff driver", &driver), ("pager", &pager), ("ssh command", &ssh), ("editor", &editor), ("smudge filter", &smudge), ("included clean filter", &included)];
    let ran: Vec<&str> = named.iter().filter(|(_, marker)| marker.exists()).map(|(name, _)| *name).collect();
    for (_, marker) in named {
        std::fs::remove_file(marker).ok();
    }
    assert!(ran.is_empty(), "status or diff ran a program the repository's configuration names: {ran:?}");
}

#[cfg(unix)]
#[test]
fn an_untracked_link_to_a_file_outside_the_repository_is_shown_as_a_link_and_not_followed() {
    let repo = Repo::with_one_commit("untracked-link");
    let outside = repo.dir.with_file_name(format!("{}-linktarget.txt", repo.dir.file_name().unwrap().to_string_lossy()));
    std::fs::write(&outside, "SECRET-CONTENT-OF-THE-TARGET\n").unwrap();
    std::os::unix::fs::symlink(&outside, repo.dir.join("peek.txt")).unwrap();

    let s = status(&repo.dir).unwrap();
    assert!(s.files.iter().any(|f| f.path == "peek.txt"), "the control: the link is listed as an untracked file: {:?}", s.files);
    let d = diff(&repo.dir, "peek.txt", DiffArea::Untracked);
    std::fs::remove_file(&outside).ok();
    let d = d.expect("an untracked link can be shown");
    assert!(!d.text.contains("SECRET-CONTENT"), "the diff followed the link and showed the file it points at: {}", d.text);
    assert!(d.text.contains("120000") || d.text.contains("linktarget"), "git shows a link as a link: {}", d.text);
}

#[test]
fn reading_a_repository_never_runs_its_hooks_and_status_does_not_rewrite_its_index() {
    let repo = Repo::with_one_commit("no-index-hook");
    let marker = marker_in("index-hook");
    std::fs::remove_file(&marker).ok();
    let hook = repo.dir.join(".git").join("hooks").join("post-index-change");
    std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
    std::fs::write(&hook, format!("#!/bin/sh\ntouch '{}'\n", slash(&marker))).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let index = repo.dir.join(".git").join("index");
    // Stale stat information: the same text written again, so git must look at the file to know it is unchanged,
    // and may then write the refreshed index back.
    let make_stale = || {
        std::thread::sleep(std::time::Duration::from_millis(1100));
        repo.write("a.txt", "one\ntwo\nthree\n");
    };

    make_stale();
    plain_git(&repo, &["diff", "--", "a.txt"]);
    assert!(marker.exists(), "the control: plain `git diff` runs the post-index-change hook when it refreshes the index");
    std::fs::remove_file(&marker).unwrap();

    type Read<'a> = (&'a str, Box<dyn Fn() + 'a>);
    let reads: Vec<Read> = vec![
        ("an unstaged diff", Box::new(|| drop(diff(&repo.dir, "a.txt", DiffArea::Unstaged).unwrap()))),
        ("a staged diff", Box::new(|| drop(diff(&repo.dir, "a.txt", DiffArea::Staged).unwrap()))),
        ("a status", Box::new(|| drop(status(&repo.dir).unwrap()))),
    ];
    for (what, read) in reads {
        make_stale();
        read();
        let ran = marker.exists();
        std::fs::remove_file(&marker).ok();
        assert!(!ran, "{what} ran the repository's post-index-change hook");
    }

    // `status` honours the request not to take optional locks, so it leaves the index as it found it. (`git diff` does
    // not: it can refresh the index and write it back once, after which the files' times are current and it stops.)
    make_stale();
    let before = std::fs::read(&index).unwrap();
    status(&repo.dir).unwrap();
    assert_eq!(before, std::fs::read(&index).unwrap(), "a status rewrote the index");
}

// ---- trusting a repository's filters ------------------------------------------------------------------
//
// Filters are off by default. An owner who trusts a repository can ask for its filters to run, which is what makes
// a file that git-lfs or keyword expansion governs show as git itself shows it. That is the one thing trust changes.

#[test]
fn a_trusted_repository_has_its_filters_run_and_an_untrusted_one_does_not() {
    let (repo, marker) = repo_with_a_spying_filter("trust-spy", "spy", "clean");

    status_trusting(&repo.dir, false).unwrap();
    diff_trusting(&repo.dir, "a.txt", DiffArea::Unstaged, false).unwrap();
    let ran_untrusted = marker.exists();
    std::fs::remove_file(&marker).ok();
    assert!(!ran_untrusted, "an untrusted repository's filter ran");

    status_trusting(&repo.dir, true).unwrap();
    let ran_for_status = marker.exists();
    std::fs::remove_file(&marker).ok();
    assert!(ran_for_status, "a trusted repository's filter was not run by status");

    diff_trusting(&repo.dir, "a.txt", DiffArea::Unstaged, true).unwrap();
    let ran_for_diff = marker.exists();
    std::fs::remove_file(&marker).ok();
    assert!(ran_for_diff, "a trusted repository's filter was not run by diff");
}

#[test]
fn trusting_a_repository_shows_a_content_changing_filter_the_way_git_does_and_says_nothing_about_it() {
    let repo = Repo::new("trust-kw");
    repo.write(".gitattributes", "*.txt filter=kw\n");
    repo.git(&["config", "filter.kw.clean", "sed 's/@ID:[a-z]*@/@ID@/'"]);
    repo.write("a.txt", "title @ID:abc@\n");
    repo.commit_all("first");
    std::thread::sleep(std::time::Duration::from_millis(1100));
    repo.write("a.txt", "title @ID:abc@\n");

    // untrusted: listed as modified, and told so
    let off = status_trusting(&repo.dir, false).unwrap();
    assert!(off.files.iter().any(|f| f.path == "a.txt" && f.worktree.as_deref() == Some("M")), "{:?}", off.files);
    assert!(off.notices.join(" | ").contains("kw"), "{:?}", off.notices);

    // trusted: as git itself shows it (unchanged), with no notice about filters that were not run
    let on = status_trusting(&repo.dir, true).unwrap();
    assert!(!on.files.iter().any(|f| f.path == "a.txt"), "the filter ran, so the file is unchanged: {:?}", on.files);
    assert!(on.notices.iter().all(|n| !n.contains("kw") && !n.contains("filter")), "nothing was left unrun, so nothing to say: {:?}", on.notices);
    let on_diff = diff_trusting(&repo.dir, "a.txt", DiffArea::Unstaged, true).unwrap();
    assert!(on_diff.text.is_empty(), "{}", on_diff.text);
    assert!(on_diff.notices.iter().all(|n| !n.contains("kw")), "{:?}", on_diff.notices);
}

#[test]
fn trusting_a_repository_turns_none_of_the_other_protections_off() {
    // Trust is for filters only: textconv, an external diff, a hook and the other program-naming keys stay off.
    let repo = Repo::with_one_commit("trust-others");
    let spy = |name: &str| {
        let marker = marker_in(&format!("trust-{name}"));
        std::fs::remove_file(&marker).ok();
        marker
    };
    let (filter, textconv, external, hook) = (spy("filter"), spy("textconv"), spy("external"), spy("hook"));
    let touch = |marker: &Path| format!("touch '{}'", slash(marker));
    repo.write(".gitattributes", "*.txt filter=spy diff=x\n");
    repo.git(&["config", "filter.spy.clean", &format!("{}; cat", touch(&filter))]);
    repo.git(&["config", "diff.x.textconv", &format!("{}; cat", touch(&textconv))]);
    repo.git(&["config", "diff.external", &touch(&external)]);
    let hook_path = repo.dir.join(".git").join("hooks").join("post-index-change");
    std::fs::create_dir_all(hook_path.parent().unwrap()).unwrap();
    std::fs::write(&hook_path, format!("#!/bin/sh\n{}\n", touch(&hook))).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&hook_path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    repo.commit_all("attributes");
    std::thread::sleep(std::time::Duration::from_millis(1100));
    repo.write("a.txt", "one\nTWO\nthree\n");
    for marker in [&filter, &textconv, &external, &hook] {
        std::fs::remove_file(marker).ok();
    }

    status_trusting(&repo.dir, true).unwrap();
    diff_trusting(&repo.dir, "a.txt", DiffArea::Unstaged, true).unwrap();
    diff_trusting(&repo.dir, "a.txt", DiffArea::Staged, true).unwrap();
    let ran: Vec<&str> = [("filter", &filter), ("textconv", &textconv), ("external diff", &external), ("hook", &hook)]
        .into_iter()
        .filter(|(_, marker)| marker.exists())
        .map(|(name, _)| name)
        .collect();
    for marker in [&filter, &textconv, &external, &hook] {
        std::fs::remove_file(marker).ok();
    }
    assert_eq!(ran, ["filter"], "a trusted repository runs its filters and nothing else it names: {ran:?}");
}

#[test]
fn a_filter_name_that_cannot_be_overridden_does_not_stop_a_trusted_repository_from_opening() {
    // Untrusted, such a repository is refused (above); trusted, nothing is overridden, so there is nothing to refuse.
    let repo = Repo::with_one_commit("trust-equals");
    repo.write(".gitattributes", "*.txt filter=a=b\n");
    let mut config = std::fs::read_to_string(repo.dir.join(".git").join("config")).unwrap();
    config.push_str("[filter \"a=b\"]\n\tclean = cat\n");
    std::fs::write(repo.dir.join(".git").join("config"), config).unwrap();
    repo.write("a.txt", "one\nTWO\nthree\n");

    assert!(matches!(status_trusting(&repo.dir, false), Err(GitError::Failed(_))), "the control: untrusted, it is refused");
    let on = status_trusting(&repo.dir, true).expect("a trusted repository opens");
    assert!(on.files.iter().any(|f| f.path == "a.txt"));
}

#[test]
fn a_trusted_repository_runs_no_hook_even_when_reading_refreshes_its_index() {
    // The earlier check changes a file, so git never refreshes the index and a hook has no reason to run. Here the
    // same text is written again with a newer time: git must look at the file, and plain git refreshes the index and
    // runs the hook; a trusted read must not.
    let repo = Repo::with_one_commit("stale-index-hook");
    let marker = marker_in("stale-index-hook");
    std::fs::remove_file(&marker).ok();
    let hook = repo.dir.join(".git").join("hooks").join("post-index-change");
    std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
    std::fs::write(&hook, format!("#!/bin/sh\ntouch '{}'\n", slash(&marker))).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let make_stale = || {
        std::thread::sleep(std::time::Duration::from_millis(1100));
        repo.write("a.txt", "one\ntwo\nthree\n");
    };

    make_stale();
    plain_git(&repo, &["diff", "--", "a.txt"]);
    assert!(marker.exists(), "the control: plain `git diff` runs the post-index-change hook when it refreshes the index");
    std::fs::remove_file(&marker).unwrap();

    type Read<'a> = (&'a str, Box<dyn Fn() + 'a>);
    let reads: Vec<Read> = vec![
        ("a trusted unstaged diff", Box::new(|| drop(diff_trusting(&repo.dir, "a.txt", DiffArea::Unstaged, true).unwrap()))),
        ("a trusted staged diff", Box::new(|| drop(diff_trusting(&repo.dir, "a.txt", DiffArea::Staged, true).unwrap()))),
        ("a trusted status", Box::new(|| drop(status_trusting(&repo.dir, true).unwrap()))),
    ];
    for (what, read) in reads {
        make_stale();
        read();
        let ran = marker.exists();
        std::fs::remove_file(&marker).ok();
        assert!(!ran, "{what} ran the repository's post-index-change hook");
    }
}

#[test]
fn a_trusted_repository_does_not_have_its_file_system_monitor_started() {
    let repo = Repo::with_one_commit("trust-fsmonitor");
    let marker = marker_in("trust-fsmonitor");
    std::fs::remove_file(&marker).ok();
    repo.git(&["config", "core.fsmonitor", &format!("touch '{}'", slash(&marker))]);
    repo.write("a.txt", "one\nTWO\nthree\n");

    plain_git(&repo, &["status", "--porcelain"]);
    assert!(marker.exists(), "the control: plain `git status` runs the configured file-system monitor program");
    std::fs::remove_file(&marker).unwrap();

    status_trusting(&repo.dir, true).unwrap();
    diff_trusting(&repo.dir, "a.txt", DiffArea::Unstaged, true).unwrap();
    let ran = marker.exists();
    std::fs::remove_file(&marker).ok();
    assert!(!ran, "a trusted read started the repository's file-system monitor program");
}

#[test]
fn a_trusted_repository_has_its_filter_run_for_an_untracked_file_too() {
    let (repo, marker) = repo_with_a_spying_filter("trust-untracked", "spy", "clean");
    repo.write("new.txt", "brand new\n");

    diff_trusting(&repo.dir, "new.txt", DiffArea::Untracked, false).unwrap();
    let ran_untrusted = marker.exists();
    std::fs::remove_file(&marker).ok();
    assert!(!ran_untrusted, "an untrusted untracked diff ran the filter");

    diff_trusting(&repo.dir, "new.txt", DiffArea::Untracked, true).unwrap();
    let ran_trusted = marker.exists();
    std::fs::remove_file(&marker).ok();
    assert!(ran_trusted, "a trusted untracked diff did not run the filter, though a trusted repository's filters are run");
}

#[test]
fn a_trusted_repository_with_a_failing_required_filter_gets_git_s_own_error_and_an_untrusted_one_does_not() {
    // `required` makes git fail when the filter does. Untrusted, it is switched off with the filter, so the panel
    // still works; trusted, the filter is git's to run, and its failure is reported as git reports it.
    let repo = Repo::with_one_commit("trust-required");
    repo.write(".gitattributes", "*.txt filter=failing\n");
    repo.git(&["config", "filter.failing.clean", "false"]);
    repo.git(&["config", "filter.failing.required", "true"]);
    std::thread::sleep(std::time::Duration::from_millis(1100));
    repo.write("a.txt", "one\ntwo\nthree\n");

    assert!(status_trusting(&repo.dir, false).is_ok(), "untrusted, a required filter must not stop the panel");
    match status_trusting(&repo.dir, true) {
        Err(GitError::Failed(why)) => assert!(why.to_lowercase().contains("filter"), "{why}"),
        other => panic!("a trusted repository's failing required filter must be reported, got {other:?}"),
    }
}

#[test]
fn a_huge_diff_is_cut_at_the_limit_and_says_so() {
    let repo = Repo::with_one_commit("diff-huge");
    let big: String = (0..60_000).map(|i| format!("line {i:06} of a very long file for the size limit\n")).collect();
    repo.write("a.txt", &big);
    assert!(big.len() > 3 * MAX_DIFF_BYTES / 2);
    let d = diff(&repo.dir, "a.txt", DiffArea::Unstaged).unwrap();
    assert!(d.truncated);
    assert!(d.text.len() <= MAX_DIFF_BYTES, "{} bytes", d.text.len());
    assert!(d.text.len() > MAX_DIFF_BYTES / 2, "the beginning must still be shown");
}

#[test]
fn a_binary_change_is_marked_binary_instead_of_shown_as_text() {
    let repo = Repo::new("diff-binary");
    std::fs::write(repo.dir.join("img.bin"), [0u8, 1, 2, 3, 0, 255]).unwrap();
    repo.commit_all("bin");
    std::fs::write(repo.dir.join("img.bin"), [0u8, 9, 9, 9, 0, 254]).unwrap();
    let d = diff(&repo.dir, "img.bin", DiffArea::Unstaged).unwrap();
    assert!(d.binary, "{}", d.text);
    assert!(!d.truncated);
}

// Git prints paths from the root of the repository, so naming a directory inside it must not change them,
// and a path given to diff is from the root as well.
#[test]
fn naming_a_directory_inside_the_repository_gives_paths_from_its_root() {
    let repo = Repo::with_one_commit("subdir");
    repo.write("deep/er/inner.txt", "one\n");
    repo.commit_all("inner");
    repo.write("deep/er/inner.txt", "TWO\n");
    repo.write("deep/er/new.txt", "n\n");
    let inside = repo.dir.join("deep").join("er");
    let s = status(&inside).unwrap();
    let mut paths: Vec<&str> = s.files.iter().map(|f| f.path.as_str()).collect();
    paths.sort();
    assert_eq!(paths, ["deep/er/inner.txt", "deep/er/new.txt"]);
    let changed = diff(&inside, "deep/er/inner.txt", DiffArea::Unstaged).unwrap();
    assert!(changed.text.contains("+TWO"), "{}", changed.text);
    let fresh = diff(&inside, "deep/er/new.txt", DiffArea::Untracked).unwrap();
    assert!(fresh.text.contains("+n"), "{}", fresh.text);
}

// ---- a submodule's own configuration (work order f97bbd79) -------------------------------------------------

/// A repository with a submodule `vendor` that has moved on by one commit, and whose own configuration names a program
/// (as its external diff, or as the textconv its own `.gitattributes` gives its text files), and the repository's
/// `diff.submodule=diff`, which asks git to look inside submodules for a diff and so to read that configuration.
fn a_repository_with_a_moved_submodule(tag: &str, marker: &Path, textconv: bool) -> (Repo, PathBuf) {
    let repo = Repo::with_one_commit(tag);
    let inner = std::env::temp_dir().join(format!("git-test-{}-{tag}-inner", std::process::id()));
    force_remove(&inner);
    std::fs::create_dir_all(&inner).unwrap();
    git_in(&inner, &["init", "-q", "-b", "main"]);
    std::fs::write(inner.join("i.txt"), "i1\n").unwrap();
    git_in(&inner, &["add", "-A"]);
    git_in(&inner, &["commit", "-q", "-m", "inner"]);
    repo.git(&["-c", "protocol.file.allow=always", "submodule", "add", "-q", &slash(&inner), "vendor"]);
    repo.commit_all("adds the submodule");
    let vendor = repo.dir.join("vendor");
    std::fs::write(vendor.join("i.txt"), "i1\ni2\n").unwrap();
    if textconv {
        std::fs::write(vendor.join(".gitattributes"), "*.txt diff=conv\n").unwrap();
    }
    git_in(&vendor, &["add", "-A"]);
    git_in(&vendor, &["-c", "commit.gpgsign=false", "commit", "-q", "-m", "inner moves"]);
    if textconv {
        git_in(&vendor, &["config", "diff.conv.textconv", &format!("touch '{}'; cat", slash(marker))]);
    } else {
        git_in(&vendor, &["config", "diff.external", &format!("touch '{}'", slash(marker))]);
    }
    repo.git(&["config", "diff.submodule", "diff"]);
    (repo, inner)
}

#[test]
fn diff_does_not_run_a_program_a_submodules_own_configuration_names_when_git_is_asked_to_look_inside_submodules() {
    no_program_runs_for_a_moved_submodule("sub-external", false);
}

#[test]
fn diff_does_not_run_a_textconv_program_a_submodules_own_attributes_and_configuration_name_when_git_is_asked_to_look_inside_submodules() {
    // the same exposure by the other program git runs inside a submodule: a textconv, named by the submodule's own
    // `.gitattributes` and configuration (work order 3a5b10f0, task 1: the gap asked for the adversarial test, and the
    // external-diff one was made first)
    no_program_runs_for_a_moved_submodule("sub-textconv", true);
}

fn no_program_runs_for_a_moved_submodule(tag: &str, textconv: bool) {
    let marker = marker_in(tag);
    std::fs::remove_file(&marker).ok();
    let (repo, inner) = a_repository_with_a_moved_submodule(tag, &marker, textconv);
    // the control: plain git does look inside the submodule and does run the program its configuration names, in
    // both areas, so the absence of the marker below means something
    plain_git(&repo, &["diff", "--", "vendor"]);
    assert!(marker.exists(), "the control: plain `git diff` must run the submodule's program when diff.submodule=diff");
    std::fs::remove_file(&marker).unwrap();
    repo.git(&["add", "vendor"]);
    plain_git(&repo, &["diff", "--cached", "--", "vendor"]);
    assert!(marker.exists(), "the control: plain `git diff --cached` must run the submodule's program when diff.submodule=diff");
    std::fs::remove_file(&marker).unwrap();
    repo.git(&["reset", "-q", "--", "vendor"]);

    let mut shown = vec![(DiffArea::Unstaged, diff(&repo.dir, "vendor", DiffArea::Unstaged).unwrap())];
    shown.push((DiffArea::Unstaged, diff_trusting(&repo.dir, "vendor", DiffArea::Unstaged, true).unwrap()));
    repo.git(&["add", "vendor"]);
    shown.push((DiffArea::Staged, diff(&repo.dir, "vendor", DiffArea::Staged).unwrap()));
    let ran = marker.exists();
    std::fs::remove_file(&marker).ok();
    force_remove(&inner);
    assert!(!ran, "a diff ran a program a submodule's own configuration names");
    for (area, d) in &shown {
        assert!(d.text.contains("Subproject commit"), "{area:?}: {}", d.text);
    }
}

#[test]
fn a_partial_clone_made_by_git_clone_is_read_by_the_panel_with_no_transport_so_no_program_the_repository_names_runs() {
    let origin = Repo::with_one_commit("lazy-origin");
    origin.git(&["config", "uploadpack.allowFilter", "true"]);
    origin.git(&["config", "uploadpack.allowAnySHA1InWant", "true"]);
    let slashed = slash(&origin.dir);
    let url = if slashed.starts_with('/') { format!("file://{slashed}") } else { format!("file:///{slashed}") };
    let dest = std::env::temp_dir().join(format!("git-test-{}-lazy-dest", std::process::id()));
    force_remove(&dest);
    git_in(&std::env::temp_dir(), &["clone", "-q", "--filter=blob:none", "--no-checkout", &url, &dest.to_string_lossy()]);
    // what `git clone` itself wrote makes this a partial clone: nothing here sets the key by hand
    let written = git_in(&dest, &["config", "--get-regexp", "^remote\\..*\\.promisor$"]);
    assert!(!written.trim().is_empty(), "git clone --filter did not mark the remote as a promisor, so this test would prove nothing");
    // from now on the remote is somewhere git would reach with a program the repository names; the trailing `#` keeps the
    // arguments git adds to the command from reaching `touch`
    let marker = marker_in("lazy");
    std::fs::remove_file(&marker).ok();
    git_in(&dest, &["config", "remote.origin.url", "ssh://trap@invalid.example/x"]);
    git_in(&dest, &["config", "core.sshCommand", &format!("touch '{}' #", slash(&marker))]);
    // a repository can also say that it allows the transport: the environment must beat that
    git_in(&dest, &["config", "protocol.ssh.allow", "always"]);
    // the control: the staged diff of a file the index lacks needs its blob from the HEAD tree, which a partial clone
    // does not have, so plain git fetches it and so runs the program
    let _ = Command::new("git").current_dir(&dest).args(["diff", "--cached", "--", "a.txt"]).env("GIT_TERMINAL_PROMPT", "0").output().unwrap();
    assert!(marker.exists(), "plain git did not run the program the repository names, so this test would prove nothing");
    std::fs::remove_file(&marker).unwrap();

    let status_outcome = status(&dest);
    let diff_outcome = diff(&dest, "a.txt", DiffArea::Staged);
    let ran = marker.exists();
    std::fs::remove_file(&marker).ok();
    force_remove(&dest);
    assert!(!ran, "the panel fetched objects with a program the repository names: {status_outcome:?} {diff_outcome:?}");
}

#[test]
fn a_diff_for_a_directory_that_is_not_a_repository_is_an_error_that_says_so() {
    let dir = std::env::temp_dir().join(format!("git-plain-diff-{}", std::process::id()));
    force_remove(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let err = diff(&dir, "a.txt", DiffArea::Unstaged).unwrap_err();
    force_remove(&dir);
    assert!(matches!(err, GitError::NotARepository(_)), "{err:?}");
}
