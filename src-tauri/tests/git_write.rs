// The git write operations the Git panel offers (work order 32f45a11, review items 21 and 28): stage, unstage, discard, commit, branch,
// history and push. Each runs the real git command line in a temporary repository. Push is outward-facing, so what it must refuse is
// tested as much as what it does: another branch than the one named, the default branch without a second yes, a detached head.
use std::path::{Path, PathBuf};
use std::process::Command;

use dream_command_lib::commands::git::{branch_create, commit, discard, history, push, stage, status, unstage, worktree_add, worktree_prune, worktree_remove, worktree_states, worktrees, GitError};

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
    String::from_utf8_lossy(&out.stdout).trim().to_string()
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

struct Repo {
    dir: PathBuf,
    remote: PathBuf,
}

impl Repo {
    /// A repository on `main` with one commit, and a bare repository to push to as `origin`.
    fn new(tag: &str) -> Self {
        let base = std::env::temp_dir().join(format!("git-write-{}-{tag}", std::process::id()));
        force_remove(&base);
        let dir = base.join("work");
        let remote = base.join("remote.git");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::create_dir_all(&remote).unwrap();
        git_in(&remote, &["init", "--bare", "-b", "main"]);
        git_in(&dir, &["init", "-b", "main"]);
        git_in(&dir, &["config", "core.autocrlf", "false"]);
        // the commits the app makes use the repository's own identity: set one so the test does not depend on the machine's
        git_in(&dir, &["config", "user.name", "Test"]);
        git_in(&dir, &["config", "user.email", "test@example.com"]);
        std::fs::write(dir.join("a.txt"), "one\n").unwrap();
        git_in(&dir, &["add", "a.txt"]);
        git_in(&dir, &["commit", "-m", "first"]);
        git_in(&dir, &["remote", "add", "origin", remote.to_str().unwrap()]);
        Repo { dir, remote }
    }
    fn write(&self, name: &str, text: &str) {
        std::fs::write(self.dir.join(name), text).unwrap();
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        force_remove(self.dir.parent().unwrap());
    }
}

fn staged(repo: &Repo) -> Vec<String> {
    status(&repo.dir).unwrap().files.into_iter().filter(|f| f.index.is_some()).map(|f| f.path).collect()
}

#[test]
fn stage_and_unstage_move_a_file_in_and_out_of_the_index_and_a_commit_takes_only_what_is_staged() {
    let r = Repo::new("stage");
    r.write("a.txt", "one\ntwo\n");
    r.write("b.txt", "new\n");
    stage(&r.dir, &["a.txt".into()]).unwrap();
    assert_eq!(staged(&r), ["a.txt"]);
    stage(&r.dir, &["b.txt".into()]).unwrap();
    unstage(&r.dir, &["b.txt".into()]).unwrap();
    assert_eq!(staged(&r), ["a.txt"]);
    let said = commit(&r.dir, "  add a line  ").unwrap();
    assert!(!said.is_empty());
    assert_eq!(git_in(&r.dir, &["log", "-1", "--format=%s"]), "add a line");
    assert_eq!(git_in(&r.dir, &["show", "--name-only", "--format=", "HEAD"]), "a.txt", "b.txt was not staged, so it is not in the commit");
    // nothing staged, or no words: refused, and no commit is made
    assert!(matches!(commit(&r.dir, "again"), Err(GitError::Said(_))), "nothing is staged");
    stage(&r.dir, &["b.txt".into()]).unwrap();
    assert!(matches!(commit(&r.dir, "   "), Err(GitError::Said(_))), "a commit needs a message");
    assert_eq!(git_in(&r.dir, &["rev-list", "--count", "HEAD"]), "2");
    // a path that leaves the repository is refused before git sees it
    assert!(matches!(stage(&r.dir, &["../x".into()]), Err(GitError::PathRefused(_))));
}

#[test]
fn discard_restores_a_tracked_file_and_removes_an_untracked_one_and_only_the_one_named() {
    let r = Repo::new("discard");
    r.write("a.txt", "changed\n");
    r.write("keep.txt", "mine\n");
    r.write("scratch.txt", "junk\n");
    discard(&r.dir, "a.txt").unwrap();
    assert_eq!(std::fs::read_to_string(r.dir.join("a.txt")).unwrap(), "one\n");
    discard(&r.dir, "scratch.txt").unwrap();
    assert!(!r.dir.join("scratch.txt").exists());
    assert!(r.dir.join("keep.txt").exists(), "a file that was not named is left alone");
    assert!(matches!(discard(&r.dir, "../outside").unwrap_err(), GitError::PathRefused(_)));
}

#[test]
fn a_branch_is_made_from_a_valid_name_only_and_history_lists_the_commits_newest_first() {
    let r = Repo::new("branch");
    branch_create(&r.dir, "feat/x").unwrap();
    assert_eq!(git_in(&r.dir, &["branch", "--show-current"]), "feat/x");
    for bad in ["", "-d", "a b", "x..y", "feat/"] {
        assert!(branch_create(&r.dir, bad).is_err(), "{bad:?} is not a branch name");
    }
    r.write("a.txt", "two\n");
    stage(&r.dir, &["a.txt".into()]).unwrap();
    commit(&r.dir, "second").unwrap();
    let log = history(&r.dir, 10).unwrap();
    assert_eq!(log.iter().map(|c| c.subject.as_str()).collect::<Vec<_>>(), ["second", "first"]);
    assert_eq!(log[0].author, "Test");
    assert_eq!(history(&r.dir, 1).unwrap().len(), 1);
}

#[test]
fn push_sends_the_named_current_branch_and_nothing_else_and_never_forces() {
    let r = Repo::new("push");
    branch_create(&r.dir, "feat/x").unwrap();
    r.write("a.txt", "two\n");
    stage(&r.dir, &["a.txt".into()]).unwrap();
    commit(&r.dir, "work").unwrap();
    // the page names the branch it showed; another branch than the one checked out is refused, and nothing reaches the remote
    let refused = push(&r.dir, "main", false).unwrap_err().to_string();
    assert!(refused.contains("feat/x"), "{refused}");
    assert_eq!(git_in(&r.remote, &["branch", "--list"]), "", "the remote has no branch yet");
    let said = push(&r.dir, "feat/x", false).unwrap();
    assert!(!said.is_empty());
    assert_eq!(git_in(&r.remote, &["rev-parse", "refs/heads/feat/x"]), git_in(&r.dir, &["rev-parse", "HEAD"]));
    // the upstream is now set, so a second push of new work goes to the same place
    r.write("a.txt", "three\n");
    stage(&r.dir, &["a.txt".into()]).unwrap();
    commit(&r.dir, "more").unwrap();
    push(&r.dir, "feat/x", false).unwrap();
    assert_eq!(git_in(&r.remote, &["rev-parse", "refs/heads/feat/x"]), git_in(&r.dir, &["rev-parse", "HEAD"]));
    // history rewritten locally is not forced over the remote's
    git_in(&r.dir, &["reset", "--hard", "HEAD~1"]);
    r.write("a.txt", "different\n");
    stage(&r.dir, &["a.txt".into()]).unwrap();
    commit(&r.dir, "diverged").unwrap();
    assert!(push(&r.dir, "feat/x", false).is_err(), "a push that would overwrite the remote's work is refused");
    assert_ne!(git_in(&r.remote, &["rev-parse", "refs/heads/feat/x"]), git_in(&r.dir, &["rev-parse", "HEAD"]));
}

#[test]
fn the_default_branch_needs_a_second_yes_and_a_detached_head_cannot_be_pushed() {
    let r = Repo::new("default");
    r.write("a.txt", "two\n");
    stage(&r.dir, &["a.txt".into()]).unwrap();
    commit(&r.dir, "on main").unwrap();
    let refused = push(&r.dir, "main", false).unwrap_err().to_string();
    assert!(refused.contains("default branch"), "{refused}");
    assert_eq!(git_in(&r.remote, &["branch", "--list"]), "");
    push(&r.dir, "main", true).unwrap();
    assert_eq!(git_in(&r.remote, &["rev-parse", "refs/heads/main"]), git_in(&r.dir, &["rev-parse", "HEAD"]));
    git_in(&r.dir, &["checkout", "--detach"]);
    assert!(push(&r.dir, "main", true).is_err(), "no branch is checked out");
}

// ---- worktrees (work order df4eec16) ----

#[test]
fn a_worktree_is_made_beside_the_repository_on_its_own_branch_from_the_base_chosen_and_is_listed() {
    let repo = Repo::new("wt-add");
    git_in(&repo.dir, &["branch", "feature-base"]);
    let path = worktree_add(&repo.dir, "task/one", Some("feature-base")).unwrap();
    assert!(Path::new(&path).join("a.txt").exists(), "the files of the branch are checked out there");
    assert!(path.replace('\\', "/").ends_with("work.worktrees/task-one"), "{path}");
    let listed = worktrees(&repo.dir).unwrap();
    assert!(listed.worktrees.iter().any(|w| !w.main && w.branch.as_deref() == Some("task/one")));
    // the same branch is not checked out twice, and a base that is not a branch is refused with nothing made
    assert!(worktree_add(&repo.dir, "task/one", None).is_err());
    let err = worktree_add(&repo.dir, "task-two", Some("--upload-pack=evil")).unwrap_err();
    assert!(matches!(err, GitError::Said(_)), "{err:?}");
    assert!(worktree_add(&repo.dir, "--bad", None).is_err());
    assert!(!repo.dir.parent().unwrap().join("work.worktrees").join("task-two").exists());
}

#[test]
fn a_worktree_with_changes_is_not_removed_and_a_clean_one_is_and_the_repository_itself_never_is() {
    let repo = Repo::new("wt-remove");
    let path = worktree_add(&repo.dir, "task-three", None).unwrap();
    std::fs::write(Path::new(&path).join("new.txt"), "work\n").unwrap();
    let states = worktree_states(&repo.dir).unwrap();
    assert_eq!(states.iter().find(|s| s.path.replace('\\', "/") == path.replace('\\', "/")).map(|s| s.changed), Some(1), "{states:?}");
    let err = worktree_remove(&repo.dir, &path).unwrap_err();
    assert!(Path::new(&path).join("new.txt").exists(), "git refused and the work is still there: {err:?}");
    std::fs::remove_file(Path::new(&path).join("new.txt")).unwrap();
    worktree_remove(&repo.dir, &path).unwrap();
    assert!(!Path::new(&path).exists());
    assert!(worktree_remove(&repo.dir, repo.dir.to_str().unwrap()).is_err(), "the repository itself");
    assert!(worktree_remove(&repo.dir, repo.dir.parent().unwrap().to_str().unwrap()).is_err(), "a folder git does not list");
}

#[test]
fn prune_forgets_a_worktree_whose_folder_is_gone() {
    let repo = Repo::new("wt-prune");
    let path = worktree_add(&repo.dir, "task-four", None).unwrap();
    force_remove(Path::new(&path));
    assert_eq!(worktree_prune(&repo.dir).unwrap(), 1);
    assert!(!worktrees(&repo.dir).unwrap().worktrees.iter().any(|w| w.branch.as_deref() == Some("task-four")));
}
