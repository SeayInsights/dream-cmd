// Tests of the diff review commands (work order 7442a11e): the worktrees of a repository, what a branch changed
// against a base, and one file's diff. They drive the functions the Tauri commands call, against real repositories
// and real linked worktrees made with the git command line in a temporary directory.
use std::path::{Path, PathBuf};
use std::process::Command;

use dream_command_lib::commands::git::{
    assemble_files, classify_shallow, classify_show_ref, is_unknown_switch, parse_counts, parse_name_status, parse_numstat, parse_worktrees,
    attribute_notice, indicates_damage, review_changes, review_changes_at, review_diff, why_no_head, worktrees, worktrees_limited, GitError, MAX_BRANCHES, MAX_DIFF_BYTES, MAX_FILES,
    MAX_WORKTREES, NOT_TEXT_NOTICE,
};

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
    // both exist: main comes first
    repo.git(&["branch", "master"]);
    assert_eq!(worktrees(&repo.dir).unwrap().default_base.as_deref(), Some("main"));
    repo.git(&["branch", "-D", "master"]);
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
    // an unrelated history: an orphan branch in its own worktree (made with `checkout --orphan`, which old gits have)
    let orphan = std::env::temp_dir().join(format!("git-review-{}-no-history-wt", std::process::id()));
    force_remove(&orphan);
    repo.git(&["worktree", "add", "-q", "--detach", &orphan.to_string_lossy()]);
    git_in(&orphan, &["checkout", "-q", "--orphan", "orphan"]);
    git_in(&orphan, &["rm", "-rf", "-q", "."]);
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

// ---- what the review found wrong in the first round -----------------------------------------------------------

/// A repository, a worktree on a new branch, and the program a hostile configuration would name: a script that leaves a
/// marker. The script is run through `sh`, which git for Windows has.
struct Trap {
    marker: PathBuf,
    script: PathBuf,
}

impl Trap {
    fn new(tag: &str) -> Self {
        let marker = std::env::temp_dir().join(format!("git-review-marker-{}-{tag}", std::process::id()));
        let script = std::env::temp_dir().join(format!("git-review-script-{}-{tag}.sh", std::process::id()));
        let _ = std::fs::remove_file(&marker);
        std::fs::write(&script, format!("echo ran > '{}'\ncat \"$1\" 2>/dev/null\n", slash(&marker))).unwrap();
        Trap { marker, script }
    }
    fn program(&self) -> String {
        format!("sh {}", slash(&self.script))
    }
    fn ran(&self) -> bool {
        self.marker.exists()
    }
    fn reset(&self) {
        let _ = std::fs::remove_file(&self.marker);
    }
}

impl Drop for Trap {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.marker);
        let _ = std::fs::remove_file(&self.script);
    }
}

#[test]
fn a_submodule_whose_own_configuration_names_a_program_is_not_run_even_when_git_is_asked_to_look_inside_submodules() {
    let mut repo = Repo::new("sub-program");
    let trap = Trap::new("sub-program");
    let inner = std::env::temp_dir().join(format!("git-review-{}-sub-program-inner", std::process::id()));
    force_remove(&inner);
    std::fs::create_dir_all(&inner).unwrap();
    git_in(&inner, &["init", "-q", "-b", "main"]);
    write_in(&inner, "i.txt", "i1\n");
    commit_all_in(&inner, "inner");
    let agent = repo.worktree("sub-program-a", "wo-1818");
    git_in(&agent, &["-c", "protocol.file.allow=always", "submodule", "add", "-q", &slash(&inner), "vendor"]);
    commit_all_in(&agent, "agent adds a submodule");
    // the branch moves the submodule to a newer commit, and the submodule's own configuration names a program
    let vendor = agent.join("vendor");
    write_in(&vendor, "i.txt", "i1\ni2\n");
    commit_all_in(&vendor, "inner moves");
    git_in(&vendor, &["config", "diff.external", &trap.program()]);
    commit_all_in(&agent, "agent moves the submodule");
    // the owner's setting, here in the repository's own configuration, asks git to look inside submodules
    repo.git(&["config", "diff.submodule", "diff"]);
    // the control: plain git does look inside and does run the submodule's program, so the marker below could have appeared
    git_in(&agent, &["diff", "main", "HEAD", "--", "vendor"]);
    assert!(trap.ran(), "plain git did not run the submodule's program, so this test would prove nothing");
    trap.reset();
    let changes = review_changes(&agent, "main").expect("changes");
    let diff = review_diff(&agent, "main", &changes.head, "vendor").expect("diff");
    let ran = trap.ran();
    force_remove(&inner);
    assert!(diff.text.contains("Subproject commit"), "{}", diff.text);
    assert!(!ran, "a program a submodule's configuration names was run");
}

#[test]
fn names_that_are_not_valid_text_are_listed_approximately_without_counts_and_the_others_keep_theirs() {
    // two names that differ only in a byte that is not valid text read as the same text; a name may contain a tab
    let names = parse_name_status(b"M\0a.txt\0A\0caf\xe9.txt\0A\0caf\xe8.txt\0M\0tab\tname.txt\0");
    assert_eq!(names.len(), 4);
    let counts = parse_numstat(b"1\t0\ta.txt\x003\t1\tcaf\xe9.txt\x005\t5\tcaf\xe8.txt\x002\t2\ttab\tname.txt\0");
    assert_eq!(counts.len(), 4, "the counts are kept apart by the bytes of the name");
    let (files, notice) = assemble_files(names, &counts, MAX_FILES);
    assert_eq!(notice.as_deref(), Some(NOT_TEXT_NOTICE));
    let rows: Vec<_> = files.iter().map(|f| (f.path.as_str(), f.status.as_str(), f.added, f.removed, f.binary, f.text_name)).collect();
    assert_eq!(
        rows,
        [
            ("a.txt", "M", Some(1), Some(0), false, true),
            ("caf\u{FFFD}.txt", "A", None, None, false, false),
            ("caf\u{FFFD}.txt", "A", None, None, false, false),
            ("tab\tname.txt", "M", Some(2), Some(2), false, true)
        ]
    );
    let (only_text, none) = assemble_files(parse_name_status(b"M\0a.txt\0"), &parse_numstat(b"1\t0\ta.txt\0"), MAX_FILES);
    assert!(none.is_none() && only_text[0].text_name);
    // a text file that git printed no numbers for is shown as binary, never with 0 and 0 made up
    let (unnumbered, _) = assemble_files(parse_name_status(b"M\0x.txt\0"), &parse_numstat(b""), MAX_FILES);
    assert_eq!((unnumbered[0].added, unnumbered[0].removed, unnumbered[0].binary), (None, None, true));
    // a file with no line counts and a name that is text is binary; with the limit given, only that many rows come back
    let (limited, _) = assemble_files(parse_name_status(b"A\0x.bin\0A\0y.bin\0"), &parse_numstat(b"-\t-\tx.bin\0-\t-\ty.bin\0"), 1);
    assert_eq!(limited.len(), 1);
    assert!(limited[0].binary && limited[0].text_name);
}

#[test]
fn the_counts_of_commits_ahead_and_behind_are_read_exactly_or_refused() {
    assert_eq!(parse_counts("3\t4\n"), Some((3, 4)));
    assert_eq!(parse_counts("0 0"), Some((0, 0)));
    for bad in ["", "7", "x y", "1 x", "1 2 3", "-1 2"] {
        assert_eq!(parse_counts(bad), None, "{bad:?}");
    }
}

#[test]
fn every_read_of_a_review_is_made_at_the_commit_it_is_given_not_at_the_worktrees_head_of_the_moment() {
    let mut repo = Repo::new("pinned");
    let agent = repo.worktree("pinned-a", "wo-1919");
    write_in(&agent, "first.txt", "1\n");
    commit_all_in(&agent, "first agent commit");
    let then = review_changes(&agent, "main").expect("changes").head;
    write_in(&agent, "second.txt", "2\n");
    commit_all_in(&agent, "second agent commit");
    // the worktree is now one commit further, and the review is asked for the earlier one
    let at = review_changes_at(&agent, "main", &then).expect("changes at");
    assert_eq!(at.head, then);
    let paths: Vec<_> = at.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, ["first.txt"]);
    assert_eq!((at.ahead, at.behind), (1, 0), "ahead is counted at the commit given, not at the worktree's head");
    let now = review_changes(&agent, "main").expect("changes");
    assert_eq!((now.files.len(), now.ahead), (2, 2));
    // what is given must be a commit id, nothing else
    for bad in ["HEAD", "main", "--output=x", "", "zz".repeat(20).as_str(), &then[..39]] {
        assert!(review_changes_at(&agent, "main", bad).is_err(), "{bad:?}");
    }
}

#[test]
fn a_local_branch_named_like_a_remote_tracking_one_is_listed_once_and_wins() {
    let repo = Repo::new("same-name");
    repo.git(&["update-ref", "refs/remotes/origin/main", "HEAD"]);
    repo.git(&["branch", "origin/main"]);
    let listed = worktrees(&repo.dir).unwrap();
    assert_eq!(listed.branches.iter().filter(|b| b.as_str() == "origin/main").count(), 1, "{:?}", listed.branches);
    assert_eq!(review_changes(&repo.dir, "origin/main").unwrap().base_ref, "refs/heads/origin/main");
}

#[test]
fn a_git_without_nul_separated_worktree_lists_is_read_without_them_and_says_so() {
    let mut repo = Repo::new("no-z");
    let agent = repo.worktree("no-z-a", "wo-2020");
    let with_z = worktrees(&agent).unwrap();
    let without = worktrees_limited(&agent, None, MAX_WORKTREES, MAX_BRANCHES).unwrap();
    assert_eq!(without.worktrees, with_z.worktrees);
    assert_eq!(without.branches, with_z.branches);
    assert!(with_z.notices.is_empty(), "{:?}", with_z.notices);
    assert!(without.notices.iter().any(|n| n.contains("older than 2.36")), "{:?}", without.notices);
    // the line form, as an older git prints it, with Windows line ends and the flags that follow a path
    let printed = "worktree C:/r\r\nHEAD aaa\r\nbranch refs/heads/main\r\n\r\nworktree C:/w\r\nHEAD bbb\r\ndetached\r\nlocked reason\r\nprunable gone\r\n";
    let list = parse_worktrees(printed.as_bytes(), b'\n');
    assert_eq!(list.len(), 2);
    assert!(list[0].main && list[0].branch.as_deref() == Some("main") && list[0].path == "C:/r");
    assert!(!list[1].main && list[1].detached && list[1].locked && list[1].prunable && list[1].path == "C:/w");
}

#[test]
fn a_shallow_clone_that_shows_no_shared_history_says_the_history_may_be_missing() {
    let repo = Repo::new("shallow-src");
    repo.git(&["checkout", "-q", "-b", "wo-shallow"]);
    repo.write("branch.txt", "b\n");
    repo.commit_all("branch work");
    repo.git(&["checkout", "-q", "main"]);
    repo.write("later.txt", "l\n");
    repo.commit_all("main moves on");
    let url = if slash(&repo.dir).starts_with('/') { format!("file://{}", slash(&repo.dir)) } else { format!("file:///{}", slash(&repo.dir)) };
    let dest = std::env::temp_dir().join(format!("git-review-{}-shallow-dest", std::process::id()));
    force_remove(&dest);
    git_in(&std::env::temp_dir(), &["clone", "-q", "--depth", "1", "--branch", "wo-shallow", &url, &dest.to_string_lossy()]);
    git_in(&dest, &["fetch", "-q", "--depth", "1", "origin", "main:refs/heads/main"]);
    let err = review_changes(&dest, "main").expect_err("the shallow history shows no common ancestor");
    force_remove(&dest);
    assert!(err.to_string().contains("shallow clone"), "{err}");
    assert!(!err.to_string().contains("share no history"), "{err}");
}

#[test]
fn the_lists_are_cut_at_their_limits_and_say_so_and_a_base_outside_the_cut_still_works() {
    let mut repo = Repo::new("caps");
    let agent = repo.worktree("caps-a", "wo-2121");
    let _second = repo.worktree("caps-b", "wo-2222");
    for name in ["b1", "b2", "b3", "b4", "zzz-last"] {
        repo.git(&["branch", name]);
    }
    assert_eq!((MAX_BRANCHES, MAX_WORKTREES), (1000, 500));
    let whole = worktrees_limited(&repo.dir, Some("-z"), MAX_WORKTREES, MAX_BRANCHES).unwrap();
    assert!(!whole.truncated);
    assert_eq!(whole.worktrees.len(), 3);
    // either list cut alone says so
    let few_worktrees = worktrees_limited(&repo.dir, Some("-z"), 2, MAX_BRANCHES).unwrap();
    assert!(few_worktrees.truncated);
    assert_eq!((few_worktrees.worktrees.len(), few_worktrees.branches.len()), (2, whole.branches.len()));
    // a list exactly as long as its limit is whole, not cut
    let exact = worktrees_limited(&repo.dir, Some("-z"), whole.worktrees.len(), whole.branches.len()).unwrap();
    assert!(!exact.truncated);
    assert_eq!((exact.worktrees.len(), exact.branches.len()), (whole.worktrees.len(), whole.branches.len()));
    let few_branches = worktrees_limited(&repo.dir, Some("-z"), MAX_WORKTREES, 3).unwrap();
    assert!(few_branches.truncated);
    assert_eq!((few_branches.worktrees.len(), few_branches.branches.len()), (3, 3));
    assert_eq!(few_branches.branches, ["b1", "b2", "b3"]);
    // a branch beyond the cut is still a base, and the default base does not depend on the cut
    assert!(!few_branches.branches.iter().any(|b| b == "zzz-last"));
    assert_eq!(few_branches.default_base.as_deref(), Some("main"));
    write_in(&agent, "x.txt", "x\n");
    commit_all_in(&agent, "agent work");
    let changes = review_changes(&agent, "zzz-last").expect("a real branch beyond the list is a base");
    assert_eq!(changes.base_ref, "refs/heads/zzz-last");
}

#[test]
fn the_default_base_follows_the_head_of_any_remote_with_origin_first() {
    let repo = Repo::new("remote-heads");
    repo.git(&["branch", "trunk"]);
    repo.git(&["update-ref", "refs/remotes/upstream/trunk", "HEAD"]);
    repo.git(&["symbolic-ref", "refs/remotes/upstream/HEAD", "refs/remotes/upstream/trunk"]);
    // a remote that is not called origin: its HEAD is still said, as the local branch of that name
    assert_eq!(worktrees(&repo.dir).unwrap().default_base.as_deref(), Some("trunk"));
    // with no local branch of that name the remote-tracking one is the base
    repo.git(&["branch", "-D", "trunk"]);
    assert_eq!(worktrees(&repo.dir).unwrap().default_base.as_deref(), Some("upstream/trunk"));
    // origin is preferred when both have one, even when the other remote's name sorts first
    repo.git(&["update-ref", "refs/remotes/aaa/lead", "HEAD"]);
    repo.git(&["symbolic-ref", "refs/remotes/aaa/HEAD", "refs/remotes/aaa/lead"]);
    assert_eq!(worktrees(&repo.dir).unwrap().default_base.as_deref(), Some("aaa/lead"), "the first remote by name when there is no origin");
    repo.git(&["update-ref", "refs/remotes/origin/develop", "HEAD"]);
    repo.git(&["symbolic-ref", "refs/remotes/origin/HEAD", "refs/remotes/origin/develop"]);
    assert_eq!(worktrees(&repo.dir).unwrap().default_base.as_deref(), Some("origin/develop"));
}

#[test]
fn the_uncommitted_count_is_not_cut_at_the_size_of_the_list_it_leaves_out() {
    let mut repo = Repo::new("many-uncommitted");
    let agent = repo.worktree("many-uncommitted-a", "wo-2323");
    for i in 0..(MAX_FILES + 1) {
        std::fs::write(agent.join(format!("u{i:05}.txt")), "u\n").unwrap();
    }
    let changes = review_changes(&agent, "main").expect("changes");
    assert_eq!(changes.uncommitted, Some(MAX_FILES + 1));
    assert!(changes.notices.iter().any(|n| n.starts_with(&format!("{} changed files", MAX_FILES + 1))), "{:?}", changes.notices);
}


// ---- what the second round found wrong ----------------------------------------------------------------------

#[test]
fn a_git_that_fails_is_an_error_and_not_the_answer_no_such_branch_or_not_shallow() {
    // `show-ref --verify --quiet`: 0 found, 1 not found; any other exit is git failing
    assert!(classify_show_ref(Some(0), "").unwrap());
    assert!(!classify_show_ref(Some(1), "").unwrap());
    let failed = classify_show_ref(Some(2), "fatal: unable to read the reference store\nmore").expect_err("exit 2 is a failure");
    assert_eq!(failed.to_string(), "git failed: unable to read the reference store");
    assert!(classify_show_ref(Some(128), "").unwrap_err().to_string().contains("exit code Some(128)"));
    assert!(classify_show_ref(None, "").is_err());
    // `rev-parse --is-shallow-repository`: true or false; a git that prints the option back is not an answer
    assert!(classify_shallow(Some(0), "true\n", "").unwrap());
    assert!(!classify_shallow(Some(0), "false\n", "").unwrap());
    let printed_back = classify_shallow(Some(0), "--is-shallow-repository\n", "").expect_err("not an answer");
    assert!(printed_back.to_string().contains("does not say whether"), "{printed_back}");
    assert!(classify_shallow(Some(129), "", "error: unknown option").is_err());
}

#[test]
fn what_git_says_about_a_switch_it_does_not_know_is_recognised_and_other_complaints_are_not() {
    // the words of git before 2.36 to `-z`, and of a current git to a switch it has never had
    assert!(is_unknown_switch("error: unknown switch `z'\nusage: git worktree list [-v | --porcelain]\n"));
    assert!(is_unknown_switch("error: unknown option `no-such-switch'\nusage: git worktree list [-v | --porcelain [-z]]\n"));
    assert!(is_unknown_switch("usage: git worktree list"));
    // each of the three phrases alone is enough, so a git that words it differently is still understood
    assert!(is_unknown_switch("error: unknown switch `z'"));
    assert!(is_unknown_switch("error: unknown option `x'"));
    assert!(!is_unknown_switch("fatal: not a git repository (or any of the parent directories): .git\n"));
    assert!(!is_unknown_switch(""));
}

#[test]
fn a_git_that_does_not_know_the_nul_switch_is_asked_again_without_it_and_the_result_says_so() {
    let mut repo = Repo::new("old-git");
    let agent = repo.worktree("old-git-a", "wo-2424");
    let normal = worktrees(&agent).unwrap();
    // a switch no git knows stands in for `-z` on a git before 2.36: the same complaint, so the same way out
    let fallen_back = worktrees_limited(&agent, Some("--no-such-switch"), MAX_WORKTREES, MAX_BRANCHES).expect("read in the line form");
    assert_eq!(fallen_back.worktrees, normal.worktrees);
    assert!(fallen_back.notices.iter().any(|n| n.contains("older than 2.36")), "{:?}", fallen_back.notices);
    assert!(normal.notices.is_empty());
}

// ---- a HEAD that cannot be read: git's own words ---------------------------------------------------------------

#[test]
fn git_s_own_sentence_decides_between_no_commit_yet_and_something_wrong_and_is_relayed_as_it_was_said() {
    let said = "this worktree has no commit yet, so there is nothing to compare";
    let unborn = why_no_head("fatal: your current branch 'main' does not have any commits yet\n");
    assert!(matches!(unborn, GitError::Said(_)));
    assert_eq!(unborn.to_string(), said);
    assert_eq!(why_no_head("fatal: your current branch appears to be broken\n").to_string(), "git failed: your current branch appears to be broken");
    assert_eq!(why_no_head("fatal: bad object HEAD\n").to_string(), "git failed: bad object HEAD");
    // whatever else git says is relayed; nothing is made up
    assert_eq!(why_no_head("\n  \nerror: unable to read the ref store\n").to_string(), "git failed: error: unable to read the ref store");
    assert_eq!(why_no_head("").to_string(), "git failed: git cannot read this worktree's HEAD");
    // git's verdict is its last `fatal:` line, whatever it grumbled about first; with none, the first line is what it said
    // ... and the cause it gave first, when it gave one, is kept with it
    assert_eq!(why_no_head("error: commit-graph file is too small\nfatal: bad object HEAD\n").to_string(), "git failed: bad object HEAD (git also said: error: commit-graph file is too small)");
    // the first `error:` is the one given, not a later one
    assert_eq!(why_no_head("error: first\nerror: second\nfatal: bad object HEAD\n").to_string(), "git failed: bad object HEAD (git also said: error: first)");
    assert_eq!(why_no_head("hint: something\nfatal: bad object HEAD\n").to_string(), "git failed: bad object HEAD");
    assert_eq!(why_no_head("warning: one\nwarning: two\n").to_string(), "git failed: warning: one");
    assert_eq!(why_no_head("fatal: first\nfatal: second\n").to_string(), "git failed: second");
    // the unborn sentence is found wherever it is
    assert!(matches!(why_no_head("error: noise\nfatal: your current branch 'x' does not have any commits yet\n"), GitError::Said(_)));
    assert!(matches!(why_no_head("fatal: something unforeseen"), GitError::Failed(_)));
}

#[test]
fn every_state_of_head_that_has_fooled_the_review_is_answered_in_gits_own_words() {
    let no_commit = "this worktree has no commit yet, so there is nothing to compare";
    let broken = "git failed: your current branch appears to be broken";
    let bad_object = "git failed: bad object HEAD";
    // (what the repository is made to look like, what the review must say)
    type Setup = fn(&Repo);
    let cases: Vec<(&str, Setup, &str)> = vec![
        ("an unborn branch", |r| { r.git(&["checkout", "-q", "--orphan", "ghost"]); }, no_commit),
        ("a ref holding garbage", |r| std::fs::write(r.dir.join(".git/refs/heads/main"), "garbage\n").unwrap(), broken),
        ("a ref naming an object that is not there", |r| std::fs::write(r.dir.join(".git/refs/heads/main"), "1111111111111111111111111111111111111111\n").unwrap(), bad_object),
        ("a HEAD naming a pattern", |r| std::fs::write(r.dir.join(".git/HEAD"), "ref: refs/heads/*\n").unwrap(), broken),
        ("a HEAD naming a branch with a space", |r| std::fs::write(r.dir.join(".git/HEAD"), "ref: refs/heads/a b\n").unwrap(), broken),
        ("a HEAD naming a branch with a caret", |r| std::fs::write(r.dir.join(".git/HEAD"), "ref: refs/heads/a^b\n").unwrap(), broken),
        ("a HEAD naming a branch with two dots", |r| std::fs::write(r.dir.join(".git/HEAD"), "ref: refs/heads/a..b\n").unwrap(), broken),
        ("a symbolic ref that leads to a ref holding garbage", |r| {
            r.git(&["symbolic-ref", "refs/heads/alias", "refs/heads/other"]);
            std::fs::write(r.dir.join(".git/refs/heads/other"), "garbage\n").unwrap();
            r.git(&["symbolic-ref", "HEAD", "refs/heads/alias"]);
        }, broken),
        ("a symbolic ref that leads to a branch that does not exist", |r| {
            r.git(&["symbolic-ref", "refs/heads/alias", "refs/heads/ghost"]);
            r.git(&["symbolic-ref", "HEAD", "refs/heads/alias"]);
        }, no_commit),
        ("a chain of three symbolic refs to a branch that does not exist", |r| {
            r.git(&["symbolic-ref", "refs/heads/c", "refs/heads/ghost"]);
            r.git(&["symbolic-ref", "refs/heads/b", "refs/heads/c"]);
            r.git(&["symbolic-ref", "refs/heads/a", "refs/heads/b"]);
            r.git(&["symbolic-ref", "HEAD", "refs/heads/a"]);
        }, no_commit),
        ("an empty directory where the unborn branch's ref would be", |r| {
            r.git(&["checkout", "-q", "--orphan", "ghost"]);
            std::fs::create_dir_all(r.dir.join(".git/refs/heads/ghost")).unwrap();
        }, no_commit),
        ("a detached HEAD that names nothing", |r| std::fs::write(r.dir.join(".git/HEAD"), "2222222222222222222222222222222222222222\n").unwrap(), bad_object),
    ];
    for (index, (what, setup, expected)) in cases.into_iter().enumerate() {
        let repo = Repo::new(&format!("head-state-{index}"));
        setup(&repo);
        let err = review_changes(&repo.dir, "main").expect_err(what);
        assert_eq!(err.to_string(), expected, "{what}");
    }
}

#[test]
fn a_corrupt_branch_ref_in_a_linked_worktree_is_said_to_be_corrupt_and_not_to_be_no_commit_yet() {
    let mut repo = Repo::new("corrupt-ref");
    let agent = repo.worktree("corrupt-ref-a", "wo-2525");
    let loose = repo.dir.join(".git").join("refs").join("heads").join("wo-2525");
    std::fs::write(&loose, "garbage\n").unwrap();
    let err = review_changes(&agent, "main").expect_err("a broken ref");
    assert_eq!(err.to_string(), "git failed: your current branch appears to be broken");
    std::fs::write(&loose, "1111111111111111111111111111111111111111\n").unwrap();
    let err = review_changes(&agent, "main").expect_err("a ref that leads nowhere");
    assert_eq!(err.to_string(), "git failed: bad object HEAD");
}

#[test]
fn a_broken_branch_ref_is_left_out_of_the_base_list_and_the_list_says_so() {
    let repo = Repo::new("broken-listed");
    repo.git(&["branch", "good"]);
    repo.git(&["branch", "bad"]);
    std::fs::write(repo.dir.join(".git").join("refs").join("heads").join("bad"), "garbage\n").unwrap();
    let listed = worktrees(&repo.dir).expect("the list is still made");
    assert!(listed.branches.contains(&"good".to_string()) && !listed.branches.contains(&"bad".to_string()), "{:?}", listed.branches);
    assert!(
        listed.notices.iter().any(|n| n == "Git reported a problem while listing the branches: ignoring broken ref refs/heads/bad"),
        "{:?}",
        listed.notices
    );
    // a list with nothing broken says nothing
    let clean = Repo::new("broken-listed-clean");
    assert!(worktrees(&clean.dir).unwrap().notices.is_empty());
}

#[test]
fn a_ref_with_a_broken_name_is_left_out_of_the_base_list_and_the_list_says_so() {
    let repo = Repo::new("broken-name");
    let head = repo.git(&["rev-parse", "HEAD"]);
    // a ref file whose name git will not accept ("a b" has a space): git warns "ignoring ref with broken name"
    std::fs::write(repo.dir.join(".git").join("refs").join("heads").join("a b"), head.trim().to_string() + "\n").unwrap();
    let listed = worktrees(&repo.dir).expect("the list is still made");
    assert!(!listed.branches.iter().any(|b| b.contains("a b")), "{:?}", listed.branches);
    assert!(listed.notices.iter().any(|n| n.starts_with("Git reported a problem while listing the branches:") && n.contains("a b")), "{:?}", listed.notices);
}

// ---- what the eighth round found wrong: git's behaviour that depends on configuration, replace refs and operations ----

#[test]
fn what_git_says_with_exit_1_from_merge_base_is_damage_only_when_it_says_it_could_not_read() {
    // each phrase alone is enough
    for damage in ["error: Could not read 1234abcd\n", "error: unable to read 1111", "error: bad object x", "error: object abc is missing", "\n  \nfatal: whatever"] {
        assert!(indicates_damage(damage), "{damage:?}");
    }
    for remark in ["", "error: commit-graph file is too small\n", "hint: Support for <GIT_DIR>/info/grafts is deprecated\n", "warning: unrelated remark\n"] {
        assert!(!indicates_damage(remark), "{remark:?}");
    }
}

#[test]
fn a_setting_that_asks_git_to_ignore_submodules_does_not_hide_a_branch_that_only_moves_one() {
    let mut repo = Repo::new("ignore-submodules");
    let inner = std::env::temp_dir().join(format!("git-review-{}-ignore-submodules-inner", std::process::id()));
    force_remove(&inner);
    std::fs::create_dir_all(&inner).unwrap();
    git_in(&inner, &["init", "-q", "-b", "main"]);
    write_in(&inner, "i.txt", "i1\n");
    commit_all_in(&inner, "inner");
    let agent = repo.worktree("ignore-submodules-a", "wo-4040");
    git_in(&agent, &["-c", "protocol.file.allow=always", "submodule", "add", "-q", &slash(&inner), "vendor"]);
    commit_all_in(&agent, "adds the submodule");
    repo.git(&["checkout", "-q", "main"]);
    // the branch that left the base with the submodule added, and then moves it to a newer commit
    let vendor = agent.join("vendor");
    write_in(&vendor, "i.txt", "i1\ni2\n");
    commit_all_in(&vendor, "inner moves");
    commit_all_in(&agent, "moves the submodule");
    // the owner's setting, and the repository's own for that submodule, ask git to ignore submodules
    repo.git(&["config", "diff.ignoreSubmodules", "all"]);
    repo.git(&["config", "submodule.vendor.ignore", "all"]);
    // the control: plain git then says nothing changed between the first commit and the last
    let plain = git_in(&agent, &["diff", "--name-only", "HEAD~1", "HEAD"]);
    assert_eq!(plain.trim(), "", "the setting does not hide the change from plain git, so this test would prove nothing");
    let changes = review_changes(&agent, "main").expect("changes");
    force_remove(&inner);
    let paths: Vec<_> = changes.files.iter().map(|f| f.path.as_str()).collect();
    assert!(paths.contains(&"vendor"), "{paths:?}");
}

#[test]
fn a_replace_ref_does_not_change_the_diff_the_person_reads() {
    let mut repo = Repo::new("replace-ref");
    let agent = repo.worktree("replace-ref-a", "wo-4141");
    write_in(&agent, "a.txt", "the agent's real change\n");
    commit_all_in(&agent, "agent work");
    // a replace ref (which is not pushed, so is not what merges) swaps that blob for another
    let real = git_in(&agent, &["rev-parse", "HEAD:a.txt"]).trim().to_string();
    let other = {
        let mut child = Command::new("git").current_dir(&agent).args(["hash-object", "-w", "--stdin"]).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).spawn().unwrap();
        use std::io::Write;
        child.stdin.take().unwrap().write_all(b"something else entirely\nin\nthree lines\n").unwrap();
        String::from_utf8_lossy(&child.wait_with_output().unwrap().stdout).trim().to_string()
    };
    git_in(&agent, &["replace", &real, &other]);
    // the control: plain git now shows the other content
    let plain = git_in(&agent, &["diff", "main", "HEAD", "--", "a.txt"]);
    assert!(plain.contains("something else entirely"), "the replace ref does not change plain git's diff, so this test would prove nothing: {plain}");
    let changes = review_changes(&agent, "main").expect("changes");
    let diff = review_diff(&agent, "main", &changes.head, "a.txt").expect("diff");
    assert!(diff.text.contains("the agent's real change"), "{}", diff.text);
    assert!(!diff.text.contains("something else entirely"), "{}", diff.text);
    // and the counts are the real change's: one line added, the base's three removed
    let row = changes.files.iter().find(|f| f.path == "a.txt").expect("a.txt is listed");
    assert_eq!((row.added, row.removed), (Some(1), Some(3)));
}

#[test]
fn a_replace_ref_on_a_commit_does_not_change_which_commits_and_files_the_review_counts() {
    let mut repo = Repo::new("replace-commit");
    let agent = repo.worktree("replace-commit-a", "wo-4444");
    write_in(&agent, "one.txt", "one
");
    commit_all_in(&agent, "agent work, first");
    write_in(&agent, "two.txt", "two
");
    commit_all_in(&agent, "agent work, second");
    let tip = git_in(&agent, &["rev-parse", "HEAD"]).trim().to_string();
    let tree = git_in(&agent, &["rev-parse", "HEAD^{tree}"]).trim().to_string();
    let base = git_in(&repo.dir, &["rev-parse", "main"]).trim().to_string();
    // the tip is replaced by a commit with the same tree whose parent skips the first commit: to git there is one commit
    let skipping = git_in(&agent, &["commit-tree", &tree, "-p", &base, "-m", "skips the first"]).trim().to_string();
    git_in(&agent, &["replace", &tip, &skipping]);
    let plain = git_in(&agent, &["rev-list", "--count", "main..HEAD"]);
    assert_eq!(plain.trim(), "1", "the replace ref does not change plain git, so this test would prove nothing");
    let changes = review_changes(&agent, "main").expect("changes");
    assert_eq!(changes.ahead, 2);
}

#[test]
fn a_replace_ref_that_gives_a_commit_another_tree_does_not_hide_the_files_it_changed() {
    let mut repo = Repo::new("replace-tree");
    let agent = repo.worktree("replace-tree-a", "wo-4646");
    write_in(&agent, "x.txt", "x\n");
    commit_all_in(&agent, "agent work");
    let tip = git_in(&agent, &["rev-parse", "HEAD"]).trim().to_string();
    let base = git_in(&repo.dir, &["rev-parse", "main"]).trim().to_string();
    let base_tree = git_in(&repo.dir, &["rev-parse", "main^{tree}"]).trim().to_string();
    // the agent's commit is replaced by one that has the base's tree: to git it changed nothing
    let same_as_base = git_in(&agent, &["commit-tree", &base_tree, "-p", &base, "-m", "looks like the base"]).trim().to_string();
    git_in(&agent, &["replace", &tip, &same_as_base]);
    let plain = git_in(&agent, &["diff", "--name-only", "main", "HEAD"]);
    assert_eq!(plain.trim(), "", "the replace ref does not hide the change from plain git, so this test would prove nothing");
    let changes = review_changes(&agent, "main").expect("changes");
    let paths: Vec<_> = changes.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, ["x.txt"]);
}

#[test]
fn a_revert_stopped_on_a_conflict_and_a_bisect_in_progress_are_said_to_be_in_progress() {
    let mut repo = Repo::new("in-progress-revert");
    let agent = repo.worktree("in-progress-revert-a", "wo-4545");
    write_in(&agent, "a.txt", "first agent line\n");
    commit_all_in(&agent, "agent changes the line");
    let first = git_in(&agent, &["rev-parse", "HEAD"]).trim().to_string();
    write_in(&agent, "a.txt", "second agent line\n");
    commit_all_in(&agent, "agent changes it again");
    // reverting the first change conflicts with the second
    let _ = Command::new("git").current_dir(&agent).args(["revert", "--no-edit", &first]).env("GIT_EDITOR", "true").env("GIT_AUTHOR_NAME", "T").env("GIT_AUTHOR_EMAIL", "t@e").env("GIT_COMMITTER_NAME", "T").env("GIT_COMMITTER_EMAIL", "t@e").output().unwrap();
    let changes = review_changes(&agent, "main").expect("changes");
    let revert = "A revert is in progress in this worktree and is not part of this review: only the commits already made are.";
    assert!(changes.notices.contains(&revert.to_string()), "{:?}", changes.notices);
    git_in(&agent, &["revert", "--abort"]);
    assert!(review_changes(&agent, "main").unwrap().notices.iter().all(|n| !n.contains("in progress")));
    // a bisect
    git_in(&agent, &["bisect", "start", "HEAD", &first]);
    let changes = review_changes(&agent, "main").expect("changes");
    let bisect = "A bisect is in progress in this worktree: HEAD is not the branch's own tip, so what is listed is not the whole of the branch's work.";
    assert!(changes.notices.contains(&bisect.to_string()), "{:?}", changes.notices);
    git_in(&agent, &["bisect", "reset"]);
}

#[test]
fn a_rebase_a_merge_or_a_cherry_pick_stopped_on_a_conflict_is_said_to_be_in_progress() {
    // two commits that change the same line differently, so that bringing one onto the other stops on a conflict
    let run_allowing_failure = |dir: &Path, args: &[&str]| {
        let _ = Command::new("git")
            .current_dir(dir)
            .args(args)
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_EDITOR", "true")
            .env("GIT_AUTHOR_NAME", "Test")
            .env("GIT_AUTHOR_EMAIL", "test@example.com")
            .env("GIT_COMMITTER_NAME", "Test")
            .env("GIT_COMMITTER_EMAIL", "test@example.com")
            .output()
            .unwrap();
    };
    let cases: [(&str, &str, &[&str]); 4] = [
        ("rebase", "rebase", &["rebase", "main"]),
        ("merge", "merge", &["merge", "--no-edit", "main"]),
        ("pick", "cherry-pick", &["cherry-pick", "main"]),
        // the older, patch-based rebase keeps its state in another directory
        ("apply", "rebase", &["rebase", "--apply", "main"]),
    ];
    for (tag, what, args) in cases {
        let mut repo = Repo::new(&format!("in-progress-{tag}"));
        let agent = repo.worktree(&format!("in-progress-{tag}-a"), &format!("wo-43{tag}"));
        write_in(&agent, "a.txt", "the agent's line\n");
        commit_all_in(&agent, "agent changes the line");
        repo.write("a.txt", "the base's line\n");
        repo.commit_all("base changes the line");
        run_allowing_failure(&agent, args);
        let changes = review_changes(&agent, "main").expect("changes");
        let said = if what == "rebase" {
            "A rebase is in progress in this worktree: HEAD is not the branch's own tip, so what is listed is not the whole of the branch's work.".to_string()
        } else {
            format!("A {what} is in progress in this worktree and is not part of this review: only the commits already made are.")
        };
        assert!(changes.notices.contains(&said), "{what}: {:?}", changes.notices);
    }
    // and an ordinary worktree says nothing of the kind
    let mut repo = Repo::new("in-progress-none");
    let agent = repo.worktree("in-progress-none-a", "wo-4299");
    write_in(&agent, "x.txt", "x\n");
    commit_all_in(&agent, "agent work");
    assert!(review_changes(&agent, "main").unwrap().notices.iter().all(|n| !n.contains("in progress")));
}

#[test]
fn a_merge_base_is_found_in_the_real_history_and_not_through_a_graft_or_replace_ref() {
    let mut repo = Repo::new("replace-merge-base");
    let c0 = git_in(&repo.dir, &["rev-parse", "main"]).trim().to_string();
    repo.write("b.txt", "base moves on\n");
    repo.commit_all("base moves on");
    let agent = repo.worktree("replace-merge-base-a", "wo-4747");
    write_in(&agent, "w.txt", "agent\n");
    commit_all_in(&agent, "agent work");
    let tip = git_in(&agent, &["rev-parse", "HEAD"]).trim().to_string();
    // the tip's parent is replaced by the commit before the base moved on: to git the merge-base is further back
    git_in(&agent, &["replace", "--graft", &tip, &c0]);
    let fooled = git_in(&agent, &["merge-base", "main", "HEAD"]);
    assert_eq!(fooled.trim(), c0, "the graft does not move plain git's merge-base, so this test would prove nothing");
    let changes = review_changes(&agent, "main").expect("changes");
    let paths: Vec<_> = changes.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, ["w.txt"]);
}

// ---- what the eleventh round left: attributes that make a text file read as binary -----------------------------

#[test]
fn the_notice_for_binary_rows_names_the_attribute_settings_outside_the_commits_and_only_then() {
    assert_eq!(attribute_notice(0, &["a .gitattributes that is not committed"]), None);
    assert_eq!(attribute_notice(3, &[]), None);
    assert_eq!(
        attribute_notice(1, &["a .gitattributes that is not committed"]).as_deref(),
        Some("1 row reads as binary here, and this worktree has attribute settings that are not part of the reviewed commits (a .gitattributes that is not committed): they can make text files read as binary.")
    );
    assert_eq!(
        attribute_notice(2, &["a .gitattributes that is not committed", "settings in .git/info/attributes"]).as_deref(),
        Some("2 rows read as binary here, and this worktree has attribute settings that are not part of the reviewed commits (a .gitattributes that is not committed and settings in .git/info/attributes): they can make text files read as binary.")
    );
}

#[test]
fn an_uncommitted_attributes_file_that_makes_text_read_as_binary_is_said() {
    let mut repo = Repo::new("attributes-uncommitted");
    let agent = repo.worktree("attributes-uncommitted-a", "wo-4848");
    write_in(&agent, "t.txt", "text\nmore text\n");
    commit_all_in(&agent, "agent work");
    // an attributes file the agent left in its worktree and did not commit
    write_in(&agent, ".gitattributes", "*.txt -diff\n");
    // the control: plain git then calls the text file binary
    let plain = git_in(&agent, &["diff", "--numstat", "main", "HEAD"]);
    assert!(plain.starts_with("-\t-\tt.txt"), "the attributes file does not make plain git call the file binary, so this test would prove nothing: {plain}");
    let changes = review_changes(&agent, "main").expect("changes");
    assert!(changes.files[0].binary);
    let said = "1 row reads as binary here, and this worktree has attribute settings that are not part of the reviewed commits (a .gitattributes that is not committed): they can make text files read as binary.";
    assert!(changes.notices.contains(&said.to_string()), "{:?}", changes.notices);
}

#[test]
fn settings_in_the_repositorys_own_info_attributes_that_make_text_read_as_binary_are_said() {
    let mut repo = Repo::new("attributes-info");
    let agent = repo.worktree("attributes-info-a", "wo-4949");
    write_in(&agent, "t.txt", "text\nmore text\n");
    commit_all_in(&agent, "agent work");
    let info = repo.dir.join(".git").join("info");
    std::fs::create_dir_all(&info).unwrap();
    std::fs::write(info.join("attributes"), "# a comment\n\n*.txt binary\n").unwrap();
    let plain = git_in(&agent, &["diff", "--numstat", "main", "HEAD"]);
    assert!(plain.starts_with("-\t-\tt.txt"), "info/attributes does not make plain git call the file binary, so this test would prove nothing: {plain}");
    let changes = review_changes(&agent, "main").expect("changes");
    let said = "1 row reads as binary here, and this worktree has attribute settings that are not part of the reviewed commits (settings in .git/info/attributes): they can make text files read as binary.";
    assert!(changes.notices.contains(&said.to_string()), "{:?}", changes.notices);
}

#[test]
fn no_attribute_notice_for_a_real_binary_file_a_committed_attributes_file_or_a_comment_only_info_attributes() {
    let mut repo = Repo::new("attributes-quiet");
    let agent = repo.worktree("attributes-quiet-a", "wo-5050");
    std::fs::write(agent.join("image.bin"), [0u8, 1, 2, 0, 255, 0, 7]).unwrap();
    commit_all_in(&agent, "agent adds a binary file");
    let quiet = |agent: &Path| review_changes(agent, "main").unwrap().notices.iter().all(|n| !n.contains("attribute settings"));
    assert!(quiet(&agent), "a real binary file, no attribute settings");
    // a comment-only info/attributes sets nothing
    let info = repo.dir.join(".git").join("info");
    std::fs::create_dir_all(&info).unwrap();
    std::fs::write(info.join("attributes"), "# nothing here\n\n   \n").unwrap();
    assert!(quiet(&agent), "a comment-only info/attributes");
    // a .gitattributes that is committed is part of the reviewed commits
    write_in(&agent, ".gitattributes", "*.bin binary\n");
    commit_all_in(&agent, "agent commits an attributes file");
    assert!(quiet(&agent), "a committed .gitattributes");
}

#[test]
fn an_uncommitted_attributes_file_in_a_subdirectory_is_said_too() {
    let mut repo = Repo::new("attributes-nested");
    let agent = repo.worktree("attributes-nested-a", "wo-5151");
    write_in(&agent, "sub/t.txt", "text\nmore text\n");
    commit_all_in(&agent, "agent work");
    write_in(&agent, "sub/.gitattributes", "*.txt -diff\n");
    let plain = git_in(&agent, &["diff", "--numstat", "main", "HEAD"]);
    assert!(plain.starts_with("-\t-\tsub/t.txt"), "{plain}");
    let changes = review_changes(&agent, "main").expect("changes");
    assert!(changes.notices.iter().any(|n| n.contains("a .gitattributes that is not committed")), "{:?}", changes.notices);
}

#[test]
fn an_info_attributes_that_cannot_be_read_is_said_to_be_one_that_cannot_be_read() {
    let mut repo = Repo::new("attributes-unreadable");
    let agent = repo.worktree("attributes-unreadable-a", "wo-5252");
    std::fs::write(agent.join("image.bin"), [0u8, 1, 2, 0, 255, 0, 7]).unwrap();
    commit_all_in(&agent, "agent adds a binary file");
    // a directory where the file would be: git ignores it, and it cannot be read as a file
    std::fs::create_dir_all(repo.dir.join(".git").join("info").join("attributes")).unwrap();
    let changes = review_changes(&agent, "main").expect("changes");
    assert!(changes.notices.iter().any(|n| n.contains("a .git/info/attributes that cannot be read")), "{:?}", changes.notices);
}

// ---- what the twelfth round found: more ways for a text file to read as binary, and an unbounded read ------------

/// A worktree with one text file committed on the branch, so that anything that makes it read as binary shows.
fn agent_with_a_text_file(repo: &mut Repo, tag: &str, branch: &str) -> PathBuf {
    let agent = repo.worktree(tag, branch);
    write_in(&agent, "t.txt", "text\nmore text\n");
    commit_all_in(&agent, "agent work");
    agent
}

#[test]
fn an_attributes_file_the_configuration_names_does_not_make_text_read_as_binary() {
    let mut repo = Repo::new("attributes-config");
    let agent = agent_with_a_text_file(&mut repo, "attributes-config-a", "wo-5353");
    let attributes = std::env::temp_dir().join(format!("git-review-{}-attributes-config-file.attr", std::process::id()));
    std::fs::write(&attributes, "*.txt -diff\n").unwrap();
    repo.git(&["config", "core.attributesFile", &slash(&attributes)]);
    // the control: plain git then calls the text file binary
    let plain = git_in(&agent, &["diff", "--numstat", "main", "HEAD"]);
    assert!(plain.starts_with("-\t-\tt.txt"), "the attributes file does not make plain git call the file binary, so this test would prove nothing: {plain}");
    let changes = review_changes(&agent, "main").expect("changes");
    assert!(!changes.files[0].binary, "{:?}", changes.files[0]);
    assert_eq!((changes.files[0].added, changes.files[0].removed), (Some(2), Some(0)));
    // the file has to be there for the diff too: it is the diff's own read that must not follow it
    let diff = review_diff(&agent, "main", &changes.head, "t.txt").expect("diff");
    let _ = std::fs::remove_file(&attributes);
    assert!(diff.text.contains("+text") && !diff.binary, "{}", diff.text);
}

#[test]
fn a_big_file_threshold_the_repository_lowers_does_not_make_text_read_as_binary() {
    let mut repo = Repo::new("attributes-threshold");
    let agent = agent_with_a_text_file(&mut repo, "attributes-threshold-a", "wo-5454");
    repo.git(&["config", "core.bigFileThreshold", "1"]);
    let plain = git_in(&agent, &["diff", "--numstat", "main", "HEAD"]);
    assert!(plain.starts_with("-\t-\tt.txt"), "the threshold does not make plain git call the file binary, so this test would prove nothing: {plain}");
    let changes = review_changes(&agent, "main").expect("changes");
    assert!(!changes.files[0].binary, "{:?}", changes.files[0]);
    assert_eq!((changes.files[0].added, changes.files[0].removed), (Some(2), Some(0)));
    let diff = review_diff(&agent, "main", &changes.head, "t.txt").expect("diff");
    assert!(diff.text.contains("+text") && !diff.binary, "{}", diff.text);
}

#[test]
fn only_the_first_64_kib_of_info_attributes_is_read_however_large_the_file_is() {
    let mut repo = Repo::new("attributes-large");
    let agent = agent_with_a_text_file(&mut repo, "attributes-large-a", "wo-5555");
    let info = repo.dir.join(".git").join("info");
    std::fs::create_dir_all(&info).unwrap();
    let comments = "# a comment line that does nothing at all, repeated to make the file large\n".repeat(16 * 1024);
    assert!(comments.len() > 1024 * 1024);
    // a setting at the start of a file of a megabyte is found, and the review is not held up or made to read it all
    std::fs::write(info.join("attributes"), format!("*.txt binary\n{comments}")).unwrap();
    let found = review_changes(&agent, "main").expect("changes");
    assert!(found.notices.iter().any(|n| n.contains("settings in .git/info/attributes")), "{:?}", found.notices);
    // one that only begins after the first 64 KiB is not read: the limit is what keeps a hostile file from being read whole
    std::fs::write(info.join("attributes"), format!("{comments}*.txt binary\n")).unwrap();
    let beyond = review_changes(&agent, "main").expect("changes");
    assert!(beyond.notices.iter().all(|n| !n.contains("info/attributes")), "{:?}", beyond.notices);
}

#[cfg(unix)]
#[test]
fn a_pipe_where_info_attributes_would_be_is_not_opened_and_the_review_still_answers() {
    let mut repo = Repo::new("attributes-fifo");
    let agent = agent_with_a_text_file(&mut repo, "attributes-fifo-a", "wo-5656");
    let info = repo.dir.join(".git").join("info");
    std::fs::create_dir_all(&info).unwrap();
    let made = Command::new("mkfifo").arg(info.join("attributes")).status().expect("mkfifo");
    assert!(made.success());
    // the pipe has no writer: opening and reading it would never return
    std::fs::write(agent.join("image.bin"), [0u8, 1, 2, 0, 255]).unwrap();
    commit_all_in(&agent, "agent adds a binary file");
    let (tx, rx) = std::sync::mpsc::channel();
    let path = agent.clone();
    std::thread::spawn(move || {
        let _ = tx.send(review_changes(&path, "main"));
    });
    let outcome = rx.recv_timeout(std::time::Duration::from_secs(20)).expect("the review did not answer: it opened the pipe");
    let changes = outcome.expect("changes");
    assert!(changes.notices.iter().any(|n| n.contains("a .git/info/attributes that cannot be read")), "{:?}", changes.notices);
}

#[test]
fn when_the_list_of_changed_files_was_cut_the_review_says_an_attributes_file_may_have_been_missed() {
    let mut repo = Repo::new("attributes-cut");
    let agent = repo.worktree("attributes-cut-a", "wo-5757");
    std::fs::write(agent.join("image.bin"), [0u8, 1, 2, 0, 255, 0, 7]).unwrap();
    commit_all_in(&agent, "agent adds a binary file");
    for i in 0..(MAX_FILES + 1) {
        std::fs::write(agent.join(format!("u{i:05}.txt")), "u\n").unwrap();
    }
    write_in(&agent, "zzz/.gitattributes", "*.txt -diff\n");
    let changes = review_changes(&agent, "main").expect("changes");
    assert!(changes.notices.iter().any(|n| n.contains("The list of changed files in this worktree was cut")), "{:?}", changes.notices);
    // no binary row, no such notice: a cut list of text changes is not about attributes
    let mut other = Repo::new("attributes-cut-text");
    let text_agent = agent_with_a_text_file(&mut other, "attributes-cut-text-a", "wo-5858");
    for i in 0..(MAX_FILES + 1) {
        std::fs::write(text_agent.join(format!("u{i:05}.txt")), "u\n").unwrap();
    }
    let text = review_changes(&text_agent, "main").expect("changes");
    assert!(text.notices.iter().all(|n| !n.contains("was cut")), "{:?}", text.notices);
}

#[test]
fn an_attributes_file_that_is_changed_but_has_no_binary_row_to_explain_says_nothing() {
    let mut repo = Repo::new("attributes-unrelated");
    let agent = repo.worktree("attributes-unrelated-a", "wo-5959");
    write_in(&agent, ".gitattributes", "*.md text\n");
    write_in(&agent, "t.txt", "text\n");
    commit_all_in(&agent, "agent work");
    // the attributes file is modified and not committed, but every row is text
    write_in(&agent, ".gitattributes", "*.md text\n*.rs text\n");
    let changes = review_changes(&agent, "main").expect("changes");
    assert!(changes.files.iter().all(|f| !f.binary));
    assert!(changes.notices.iter().all(|n| !n.contains("attribute settings")), "{:?}", changes.notices);
}

