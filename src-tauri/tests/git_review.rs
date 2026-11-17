// Tests of the diff review commands (work order 7442a11e): the worktrees of a repository, what a branch changed
// against a base, and one file's diff. They drive the functions the Tauri commands call, against real repositories
// and real linked worktrees made with the git command line in a temporary directory.
use std::path::{Path, PathBuf};
use std::process::Command;

use dream_command_lib::commands::git::{review_changes, review_diff, worktrees, GitError, MAX_DIFF_BYTES, MAX_FILES};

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

/// A repository on `main` with one commit, and any directories made next to it for linked worktrees.
struct Repo {
    dir: PathBuf,
    extra: Vec<PathBuf>,
}

impl Repo {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("git-review-{}-{tag}", std::process::id()));
        force_remove(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let repo = Repo { dir, extra: Vec::new() };
        repo.git(&["init", "-q", "-b", "main"]);
        repo.git(&["config", "user.name", "Test"]);
        repo.git(&["config", "user.email", "test@example.com"]);
        repo.git(&["config", "commit.gpgsign", "false"]);
        repo.git(&["config", "core.autocrlf", "false"]);
        repo.write("keep.txt", "keep\n");
        repo.write("a.txt", "one\ntwo\nthree\n");
        repo.commit_all("first");
        repo
    }

    fn git(&self, args: &[&str]) -> String {
        git_in(&self.dir, args)
    }

    fn write(&self, relative: &str, content: &str) {
        write_in(&self.dir, relative, content);
    }

    fn commit_all(&self, message: &str) {
        commit_all_in(&self.dir, message);
    }

    /// A linked worktree on a new branch started from the current HEAD.
    fn worktree(&mut self, tag: &str, branch: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("git-review-{}-{tag}-wt", std::process::id()));
        force_remove(&path);
        self.git(&["worktree", "add", "-q", "-b", branch, &path.to_string_lossy()]);
        self.extra.push(path.clone());
        path
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        for path in &self.extra {
            force_remove(path);
        }
        force_remove(&self.dir);
    }
}

fn write_in(dir: &Path, relative: &str, content: &str) {
    let path = dir.join(relative);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(path, content).unwrap();
}

fn commit_all_in(dir: &Path, message: &str) {
    git_in(dir, &["add", "-A"]);
    git_in(dir, &["commit", "-q", "-m", message]);
}

fn slash(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

fn same_place(a: &str, b: &Path) -> bool {
    let norm = |s: &str| s.replace('\\', "/").trim_end_matches('/').to_lowercase();
    norm(a) == norm(&slash(b))
}

// ---- the worktrees ----------------------------------------------------------------------------------

#[test]
fn lists_the_worktrees_of_a_repository_with_their_branches() {
    let mut repo = Repo::new("wt-list");
    let agent = repo.worktree("wt-list-a", "wo-1111");
    let listed = worktrees(&agent).expect("worktrees");
    // asked from a linked worktree it still lists the whole repository, the main working tree first
    assert_eq!(listed.worktrees.len(), 2);
    let main = &listed.worktrees[0];
    assert!(same_place(&main.path, &repo.dir), "{} vs {}", main.path, repo.dir.display());
    assert!(main.main);
    assert_eq!(main.branch.as_deref(), Some("main"));
    assert!(!main.detached && !main.bare && !main.locked && !main.prunable);
    assert_eq!(main.head.as_deref().map(str::len), Some(40));
    let linked = &listed.worktrees[1];
    assert!(same_place(&linked.path, &agent));
    assert!(!linked.main);
    assert_eq!(linked.branch.as_deref(), Some("wo-1111"));
    // the branches a base can be chosen from, and the likely one
    assert_eq!(listed.branches, ["main", "wo-1111"]);
    assert_eq!(listed.default_base.as_deref(), Some("main"));
    assert!(!listed.truncated);
}

#[test]
fn a_detached_a_locked_and_a_prunable_worktree_are_said_to_be_so() {
    let mut repo = Repo::new("wt-flags");
    let detached = std::env::temp_dir().join(format!("git-review-{}-wt-flags-d", std::process::id()));
    force_remove(&detached);
    repo.git(&["worktree", "add", "-q", "--detach", &detached.to_string_lossy()]);
    repo.extra.push(detached.clone());
    let locked = repo.worktree("wt-flags-l", "locked-branch");
    repo.git(&["worktree", "lock", "--reason", "agent running", &locked.to_string_lossy()]);
    let gone = repo.worktree("wt-flags-g", "gone-branch");
    // a worktree whose directory was deleted is prunable
    force_remove(&gone);
    let listed = worktrees(&repo.dir).expect("worktrees");
    let find = |p: &Path| listed.worktrees.iter().find(|w| same_place(&w.path, p)).unwrap_or_else(|| panic!("{} missing", p.display()));
    let d = find(&detached);
    assert!(d.detached && d.branch.is_none(), "{d:?}");
    assert!(find(&locked).locked);
    assert!(find(&gone).prunable);
    assert!(!find(&locked).prunable && !find(&locked).detached);
}

#[test]
fn the_default_base_is_main_then_master_and_absent_when_neither_exists() {
    let repo = Repo::new("base-default");
    assert_eq!(worktrees(&repo.dir).unwrap().default_base.as_deref(), Some("main"));
    repo.git(&["branch", "-m", "main", "master"]);
    assert_eq!(worktrees(&repo.dir).unwrap().default_base.as_deref(), Some("master"));
    repo.git(&["branch", "-m", "master", "trunk"]);
    assert_eq!(worktrees(&repo.dir).unwrap().default_base, None);
}

#[test]
fn the_default_base_follows_where_the_remotes_head_points() {
    let repo = Repo::new("base-origin");
    repo.git(&["branch", "develop"]);
    repo.git(&["update-ref", "refs/remotes/origin/develop", "HEAD"]);
    repo.git(&["symbolic-ref", "refs/remotes/origin/HEAD", "refs/remotes/origin/develop"]);
    let listed = worktrees(&repo.dir).unwrap();
    assert_eq!(listed.default_base.as_deref(), Some("develop"));
    // remote-tracking branches are bases too, listed after the local ones, and the remote's HEAD pointer is not one
    assert_eq!(listed.branches, ["develop", "main", "origin/develop"]);
}

#[test]
fn a_directory_that_is_not_a_repository_is_an_error() {
    let dir = std::env::temp_dir().join(format!("git-review-{}-nogit", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let err = worktrees(&dir).expect_err("not a repository");
    let _ = std::fs::remove_dir_all(&dir);
    assert!(matches!(err, GitError::NotARepository(_)), "{err:?}");
    assert!(matches!(worktrees(Path::new("Z:/no/such/dir/anywhere")), Err(GitError::NotADirectory(_))));
}

// ---- what a branch changed ---------------------------------------------------------------------------

#[test]
fn lists_the_files_a_branch_changed_against_its_base() {
    let mut repo = Repo::new("changes");
    let agent = repo.worktree("changes-a", "wo-2222");
    write_in(&agent, "a.txt", "one\ntwo changed\nthree\nfour\n");
    write_in(&agent, "new/b.txt", "b1\nb2\n");
    std::fs::remove_file(agent.join("keep.txt")).unwrap();
    commit_all_in(&agent, "agent work");
    let changes = review_changes(&agent, "main").expect("changes");
    let rows: Vec<_> = changes.files.iter().map(|f| (f.path.as_str(), f.status.as_str(), f.added, f.removed, f.binary)).collect();
    assert_eq!(
        rows,
        [("a.txt", "M", Some(2), Some(1), false), ("keep.txt", "D", Some(0), Some(1), false), ("new/b.txt", "A", Some(2), Some(0), false)]
    );
    assert_eq!(changes.total, 3);
    assert!(!changes.truncated);
    assert_eq!(changes.base, "main");
    assert_eq!(changes.base_ref, "refs/heads/main");
    assert_eq!(changes.branch.as_deref(), Some("wo-2222"));
    assert_eq!(changes.head, git_in(&agent, &["rev-parse", "HEAD"]).trim());
    assert_eq!(changes.merge_base, git_in(&repo.dir, &["rev-parse", "main"]).trim());
    assert_eq!((changes.ahead, changes.behind), (1, 0));
    assert_eq!(changes.uncommitted, Some(0));
    assert!(changes.notices.is_empty(), "{:?}", changes.notices);
}

#[test]
fn compares_with_where_the_branch_left_the_base_not_with_where_the_base_is_now() {
    let mut repo = Repo::new("moved-on");
    let agent = repo.worktree("moved-on-a", "wo-3333");
    write_in(&agent, "agent.txt", "agent\n");
    commit_all_in(&agent, "agent work");
    // the base moves on after the branch left it
    repo.write("later.txt", "later\n");
    repo.commit_all("base moves on");
    let changes = review_changes(&agent, "main").expect("changes");
    let paths: Vec<_> = changes.files.iter().map(|f| f.path.as_str()).collect();
    // the base's own new file is not the agent's change
    assert_eq!(paths, ["agent.txt"]);
    assert_eq!((changes.ahead, changes.behind), (1, 1));
}

#[test]
fn a_worktree_on_the_base_has_no_changes_and_says_so_in_numbers() {
    let repo = Repo::new("on-base");
    let changes = review_changes(&repo.dir, "main").expect("changes");
    assert!(changes.files.is_empty());
    assert_eq!((changes.total, changes.ahead, changes.behind), (0, 0, 0));
    assert!(!changes.truncated);
}

#[test]
fn a_rename_is_a_deletion_and_an_addition_and_a_binary_file_has_no_line_counts() {
    let mut repo = Repo::new("rename-binary");
    let agent = repo.worktree("rename-binary-a", "wo-4444");
    std::fs::rename(agent.join("a.txt"), agent.join("renamed.txt")).unwrap();
    std::fs::write(agent.join("image.bin"), [0u8, 1, 2, 0, 255, 0, 7]).unwrap();
    commit_all_in(&agent, "agent work");
    let changes = review_changes(&agent, "main").expect("changes");
    let rows: Vec<_> = changes.files.iter().map(|f| (f.path.as_str(), f.status.as_str(), f.binary, f.added)).collect();
    assert_eq!(rows, [("a.txt", "D", false, Some(0)), ("image.bin", "A", true, None), ("renamed.txt", "A", false, Some(3))]);
}

#[test]
fn counts_the_uncommitted_files_it_leaves_out_and_says_so() {
    let mut repo = Repo::new("uncommitted");
    let agent = repo.worktree("uncommitted-a", "wo-5555");
    write_in(&agent, "committed.txt", "c\n");
    commit_all_in(&agent, "agent work");
    write_in(&agent, "a.txt", "edited but not committed\n");
    write_in(&agent, "untracked.txt", "u\n");
    let changes = review_changes(&agent, "main").expect("changes");
    assert_eq!(changes.uncommitted, Some(2));
    // only the committed file is listed
    let paths: Vec<_> = changes.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, ["committed.txt"]);
    assert!(changes.notices.iter().any(|n| n == "2 changed files in this worktree are not committed and not part of this review."), "{:?}", changes.notices);
}

#[test]
fn a_detached_worktree_is_reviewed_with_no_branch_name() {
    let repo = Repo::new("detached-review");
    let detached = std::env::temp_dir().join(format!("git-review-{}-detached-review-wt", std::process::id()));
    force_remove(&detached);
    repo.git(&["worktree", "add", "-q", "--detach", &detached.to_string_lossy()]);
    write_in(&detached, "d.txt", "d\n");
    commit_all_in(&detached, "detached work");
    let changes = review_changes(&detached, "main").expect("changes");
    force_remove(&detached);
    assert_eq!(changes.branch, None);
    assert_eq!(changes.files.len(), 1);
}

#[test]
fn a_remote_tracking_branch_can_be_the_base_and_a_local_one_of_the_same_name_wins() {
    let mut repo = Repo::new("remote-base");
    repo.git(&["update-ref", "refs/remotes/origin/main", "HEAD"]);
    let agent = repo.worktree("remote-base-a", "wo-6666");
    write_in(&agent, "r.txt", "r\n");
    commit_all_in(&agent, "agent work");
    let remote = review_changes(&agent, "origin/main").expect("changes");
    assert_eq!(remote.base_ref, "refs/remotes/origin/main");
    assert_eq!(remote.files.len(), 1);
    assert_eq!(review_changes(&agent, "main").unwrap().base_ref, "refs/heads/main");
}

#[test]
fn a_base_that_is_not_a_branch_of_this_repository_is_refused_before_git_sees_it() {
    let mut repo = Repo::new("bad-base");
    let agent = repo.worktree("bad-base-a", "wo-7777");
    for bad in ["", "--output=owned.txt", "-p", "HEAD~1", "main^", "main:a.txt", "refs/heads/main", "no-such-branch", "main\0x"] {
        let err = review_changes(&agent, bad).expect_err(bad);
        // said in words, never as a failure of git: git was not asked
        assert!(matches!(err, GitError::PathRefused(_) | GitError::Said(_)), "{bad:?}: {err:?}");
        assert!(!err.to_string().contains("git failed"), "{bad:?}: {err}");
    }
    assert!(!agent.join("owned.txt").exists());
    assert!(!repo.dir.join("owned.txt").exists());
}

#[test]
fn a_worktree_with_no_commit_and_a_branch_with_no_shared_history_are_errors_in_words() {
    let repo = Repo::new("no-history");
    // an unrelated history: an orphan branch in its own worktree
    let orphan = std::env::temp_dir().join(format!("git-review-{}-no-history-wt", std::process::id()));
    force_remove(&orphan);
    repo.git(&["worktree", "add", "-q", "--orphan", "-b", "orphan", &orphan.to_string_lossy()]);
    let before_commit = review_changes(&orphan, "main").expect_err("no commit yet");
    assert_eq!(before_commit.to_string(), "this worktree has no commit yet, so there is nothing to compare");
    write_in(&orphan, "o.txt", "o\n");
    commit_all_in(&orphan, "unrelated");
    let unrelated = review_changes(&orphan, "main").expect_err("no shared history");
    force_remove(&orphan);
    assert_eq!(unrelated.to_string(), "this branch and the base share no history, so there is nothing to compare");
}

#[test]
fn a_list_longer_than_the_cap_is_cut_and_says_how_many_there_were() {
    let mut repo = Repo::new("many-files");
    let agent = repo.worktree("many-files-a", "wo-8888");
    let extra = 7;
    for i in 0..(MAX_FILES + extra) {
        std::fs::write(agent.join(format!("f{i:05}.txt")), "x\n").unwrap();
    }
    commit_all_in(&agent, "agent work");
    let changes = review_changes(&agent, "main").expect("changes");
    assert_eq!(changes.total, MAX_FILES + extra);
    assert_eq!(changes.files.len(), MAX_FILES);
    assert!(changes.truncated);
}

// ---- one file's diff ---------------------------------------------------------------------------------

#[test]
fn returns_the_diff_of_one_changed_file() {
    let mut repo = Repo::new("diff-one");
    let agent = repo.worktree("diff-one-a", "wo-9999");
    write_in(&agent, "a.txt", "one\ntwo changed\nthree\n");
    write_in(&agent, "other.txt", "other\n");
    commit_all_in(&agent, "agent work");
    let changes = review_changes(&agent, "main").expect("changes");
    let diff = review_diff(&agent, "main", &changes.head, "a.txt").expect("diff");
    assert!(diff.text.contains("-two\n") && diff.text.contains("+two changed\n"), "{}", diff.text);
    // one file's diff holds that file only
    assert!(!diff.text.contains("other.txt"), "{}", diff.text);
    assert!(!diff.truncated && !diff.binary);
    // against the base's later state it would show the base's work: it does not
    repo.write("a.txt", "one\ntwo\nthree\nbase added\n");
    repo.commit_all("base moves on");
    let again = review_diff(&agent, "main", &changes.head, "a.txt").expect("diff");
    assert!(!again.text.contains("base added"), "{}", again.text);
}

#[test]
fn a_binary_file_is_marked_binary_and_an_unchanged_file_has_an_empty_diff() {
    let mut repo = Repo::new("diff-binary");
    let agent = repo.worktree("diff-binary-a", "wo-1010");
    std::fs::write(agent.join("image.bin"), [0u8, 159, 146, 150, 0, 1]).unwrap();
    commit_all_in(&agent, "agent work");
    let head = review_changes(&agent, "main").unwrap().head;
    let binary = review_diff(&agent, "main", &head, "image.bin").expect("diff");
    assert!(binary.binary, "{}", binary.text);
    let unchanged = review_diff(&agent, "main", &head, "keep.txt").expect("diff");
    assert!(unchanged.text.is_empty() && !unchanged.binary && !unchanged.truncated);
}

#[test]
fn a_diff_larger_than_the_cap_is_cut_and_says_so() {
    let mut repo = Repo::new("diff-big");
    let agent = repo.worktree("diff-big-a", "wo-1212");
    let line = "a line long enough to fill the diff quickly, again and again\n";
    write_in(&agent, "big.txt", &line.repeat(MAX_DIFF_BYTES / line.len() + 4000));
    commit_all_in(&agent, "agent work");
    let head = review_changes(&agent, "main").unwrap().head;
    let diff = review_diff(&agent, "main", &head, "big.txt").expect("diff");
    assert!(diff.truncated);
    assert!(diff.text.len() <= MAX_DIFF_BYTES);
}

#[test]
fn a_diff_for_a_head_the_worktree_has_left_is_refused_not_answered_for_another_commit() {
    let mut repo = Repo::new("diff-stale");
    let agent = repo.worktree("diff-stale-a", "wo-1313");
    write_in(&agent, "a.txt", "changed\n");
    commit_all_in(&agent, "agent work");
    let head = review_changes(&agent, "main").unwrap().head;
    write_in(&agent, "a.txt", "changed again\n");
    commit_all_in(&agent, "more agent work");
    let err = review_diff(&agent, "main", &head, "a.txt").expect_err("moved on");
    assert_eq!(err.to_string(), "this worktree has moved on since the list was read: refresh to see its changes");
}

#[test]
fn a_path_that_leaves_the_repository_or_is_not_a_file_name_is_refused() {
    let mut repo = Repo::new("diff-path");
    let agent = repo.worktree("diff-path-a", "wo-1414");
    write_in(&agent, "a.txt", "changed\n");
    commit_all_in(&agent, "agent work");
    let head = review_changes(&agent, "main").unwrap().head;
    for bad in ["", "../outside.txt", "/etc/passwd", "C:/Windows/win.ini", "a/../../x", "bad\0name"] {
        let err = review_diff(&agent, "main", &head, bad).expect_err(bad);
        assert!(matches!(err, GitError::PathRefused(_)), "{bad:?}: {err:?}");
    }
    // a pathspec is a file name here, never a pattern: a glob matches nothing, so the diff is empty
    let glob = review_diff(&agent, "main", &head, "*.txt").expect("diff");
    assert!(glob.text.is_empty(), "{}", glob.text);
}

#[test]
fn a_base_or_path_that_looks_like_an_option_changes_nothing() {
    let mut repo = Repo::new("diff-option");
    let agent = repo.worktree("diff-option-a", "wo-1515");
    write_in(&agent, "a.txt", "changed\n");
    commit_all_in(&agent, "agent work");
    let head = review_changes(&agent, "main").unwrap().head;
    assert!(review_diff(&agent, "--output=owned.txt", &head, "a.txt").is_err());
    // a revision expression is not a branch either: it would resolve in git, so only the branch list refuses it
    for expression in ["HEAD", "HEAD~1", "main~0", "main^{commit}", "refs/heads/main"] {
        assert!(review_diff(&agent, expression, &head, "a.txt").is_err(), "{expression}");
    }
    let _ = review_diff(&agent, "main", &head, "--output=owned.txt");
    assert!(!agent.join("owned.txt").exists() && !repo.dir.join("owned.txt").exists());
}

#[test]
fn reading_a_review_runs_no_program_the_repository_names() {
    let mut repo = Repo::new("no-programs");
    let agent = repo.worktree("no-programs-a", "wo-1616");
    let marker = std::env::temp_dir().join(format!("git-review-marker-{}", std::process::id()));
    let script = std::env::temp_dir().join(format!("git-review-script-{}.sh", std::process::id()));
    // a program that leaves a marker, and passes its first argument through so a text conversion still has text
    std::fs::write(&script, format!("echo ran > '{}'\ncat \"$1\" 2>/dev/null\n", slash(&marker))).unwrap();
    let program = format!("sh {}", slash(&script));
    // the two programs a repository can name for a diff: an external diff and a text conversion
    repo.git(&["config", "diff.external", &program]);
    repo.git(&["config", "diff.cat.textconv", &program]);
    write_in(&agent, ".gitattributes", "*.txt diff=cat\n");
    write_in(&agent, "a.txt", "changed\n");
    commit_all_in(&agent, "agent work");
    // the control: plain git does run the repository's program, so the marker below could have appeared
    let _ = std::fs::remove_file(&marker);
    git_in(&agent, &["diff", "main", "HEAD", "--", "a.txt"]);
    assert!(marker.exists(), "the test's program is not run even by plain git, so this test would prove nothing");
    let _ = std::fs::remove_file(&marker);
    let changes = review_changes(&agent, "main").expect("changes");
    let diff = review_diff(&agent, "main", &changes.head, "a.txt").expect("diff");
    let ran = marker.exists();
    let _ = std::fs::remove_file(&marker);
    let _ = std::fs::remove_file(&script);
    assert!(diff.text.contains("+changed"), "{}", diff.text);
    assert!(!ran, "a program the repository names was run");
}

#[test]
fn a_submodule_change_is_the_recorded_commit_only() {
    let mut repo = Repo::new("submodule");
    let inner = std::env::temp_dir().join(format!("git-review-{}-inner", std::process::id()));
    force_remove(&inner);
    std::fs::create_dir_all(&inner).unwrap();
    git_in(&inner, &["init", "-q", "-b", "main"]);
    git_in(&inner, &["config", "user.name", "Test"]);
    git_in(&inner, &["config", "user.email", "test@example.com"]);
    write_in(&inner, "i.txt", "inner\n");
    commit_all_in(&inner, "inner");
    let agent = repo.worktree("submodule-a", "wo-1717");
    git_in(&agent, &["-c", "protocol.file.allow=always", "submodule", "add", "-q", &slash(&inner), "vendor"]);
    commit_all_in(&agent, "agent adds a submodule");
    let changes = review_changes(&agent, "main").expect("changes");
    let vendor = changes.files.iter().find(|f| f.path == "vendor").expect("the submodule is listed as one entry");
    assert_eq!(vendor.status, "A");
    let diff = review_diff(&agent, "main", &changes.head, "vendor").expect("diff");
    force_remove(&inner);
    assert!(diff.text.contains("Subproject commit"), "{}", diff.text);
}
