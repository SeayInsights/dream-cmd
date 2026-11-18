// Tests that a git which FAILS is reported as a failure, at every place the review asks git a yes-or-no question
// (work order 7442a11e, review rounds 2 and 3). Real git does not fail on demand, so these put a stand-in `git` first on
// the PATH: it runs the real git with the same arguments, except that it fails (with a message and an exit code) when
// the arguments contain a chosen text. The stand-in is a small program the test compiles itself with `rustc`, so it needs
// no new build target; PATH is changed for this whole process, which is why these tests live in a file of their own.
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, MutexGuard, OnceLock};

use dream_command_lib::commands::git::{review_changes, worktrees, GitError};

const SHIM: &str = r#"
use std::process::{Command, Stdio};
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--version") {
        if let Ok(fake) = std::env::var("DC_FAKE_VERSION") {
            if !fake.is_empty() {
                println!("{fake}");
                return;
            }
        }
    }
    if let Ok(needle) = std::env::var("DC_FAIL_ARG") {
        if !needle.is_empty() && args.join(" ").contains(&needle) {
            eprintln!("{}", std::env::var("DC_FAIL_MESSAGE").unwrap_or_else(|_| "fatal: injected failure".to_string()));
            std::process::exit(std::env::var("DC_FAIL_CODE").ok().and_then(|c| c.parse().ok()).unwrap_or(2));
        }
    }
    let real = std::env::var("DC_REAL_GIT").expect("DC_REAL_GIT");
    let status = Command::new(real).args(&args).stdin(Stdio::inherit()).stdout(Stdio::inherit()).stderr(Stdio::inherit()).status().expect("run the real git");
    std::process::exit(status.code().unwrap_or(1));
}
"#;

// a program a repository's configuration can be made to name: it leaves a marker at the path in DC_TRAP_MARKER
const TRAP: &str = r#"
fn main() {
    if let Ok(marker) = std::env::var("DC_TRAP_MARKER") {
        let _ = std::fs::write(marker, "ran");
    }
}
"#;

static TRAP_PATH: OnceLock<PathBuf> = OnceLock::new();
static LOCK: Mutex<()> = Mutex::new(());
static READY: OnceLock<()> = OnceLock::new();

fn find_real_git() -> PathBuf {
    let name = if cfg!(windows) { "git.exe" } else { "git" };
    let path = std::env::var_os("PATH").expect("PATH");
    std::env::split_paths(&path).map(|dir| dir.join(name)).find(|candidate| candidate.is_file()).expect("git must be installed to run these tests")
}

/// Builds the stand-in once, puts it first on the PATH, and takes the lock that keeps these tests from changing the
/// failure they ask for under each other.
fn setup() -> MutexGuard<'static, ()> {
    let guard = LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    READY.get_or_init(|| {
        let real = find_real_git();
        let dir = std::env::temp_dir().join(format!("git-review-shim-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let source = dir.join("shim.rs");
        std::fs::write(&source, SHIM).unwrap();
        let target = dir.join(if cfg!(windows) { "git.exe" } else { "git" });
        let built = Command::new("rustc").args(["--edition", "2021", "-O"]).arg(&source).arg("-o").arg(&target).output().expect("rustc must be available to run these tests");
        assert!(built.status.success(), "the stand-in git did not compile: {}", String::from_utf8_lossy(&built.stderr));
        let trap_source = dir.join("trap.rs");
        std::fs::write(&trap_source, TRAP).unwrap();
        let trap = dir.join(if cfg!(windows) { "trap.exe" } else { "trap" });
        let built = Command::new("rustc").args(["--edition", "2021", "-O"]).arg(&trap_source).arg("-o").arg(&trap).output().expect("rustc must be available to run these tests");
        assert!(built.status.success(), "the trap program did not compile: {}", String::from_utf8_lossy(&built.stderr));
        let _ = TRAP_PATH.set(trap);
        std::env::set_var("DC_REAL_GIT", &real);
        std::env::set_var("DC_FAIL_ARG", "");
        let mut paths = vec![dir];
        paths.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap()));
        std::env::set_var("PATH", std::env::join_paths(paths).unwrap());
    });
    working();
    guard
}

fn fail_when_arguments_contain(text: &str) {
    std::env::set_var("DC_FAIL_ARG", text);
}

fn working() {
    std::env::set_var("DC_FAIL_ARG", "");
    std::env::set_var("DC_FAIL_CODE", "2");
    std::env::set_var("DC_FAIL_MESSAGE", "fatal: injected failure");
    std::env::set_var("DC_FAKE_VERSION", "");
}

fn fail_with_code_and_message_when_arguments_contain(code: i32, message: &str, text: &str) {
    std::env::set_var("DC_FAIL_MESSAGE", message);
    fail_with_code_when_arguments_contain(code, text);
}

fn fail_with_code_when_arguments_contain(code: i32, text: &str) {
    std::env::set_var("DC_FAIL_CODE", code.to_string());
    std::env::set_var("DC_FAIL_ARG", text);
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
    extra: Vec<PathBuf>,
}

impl Repo {
    fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("git-review-fail-{}-{tag}", std::process::id()));
        force_remove(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let repo = Repo { dir, extra: Vec::new() };
        repo.git(&["init", "-q", "-b", "main"]);
        repo.git(&["config", "user.name", "Test"]);
        repo.git(&["config", "user.email", "test@example.com"]);
        repo.git(&["config", "commit.gpgsign", "false"]);
        std::fs::write(repo.dir.join("a.txt"), "one\n").unwrap();
        repo.git(&["add", "-A"]);
        repo.git(&["commit", "-q", "-m", "first"]);
        repo
    }

    fn git(&self, args: &[&str]) -> String {
        git_in(&self.dir, args)
    }

    fn worktree(&mut self, tag: &str, branch: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("git-review-fail-{}-{tag}-wt", std::process::id()));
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

fn said(error: &GitError) -> String {
    error.to_string()
}

#[test]
fn the_stand_in_git_passes_everything_through_until_it_is_told_to_fail() {
    let _lock = setup();
    let repo = Repo::new("control");
    // the control: with no failure asked for, the review works through the stand-in
    assert!(worktrees(&repo.dir).is_ok());
    fail_when_arguments_contain("show-ref");
    let direct = Command::new("git").current_dir(&repo.dir).args(["show-ref", "--verify", "--quiet", "refs/heads/main"]).output().unwrap();
    assert_eq!(direct.status.code(), Some(2), "the stand-in does not fail when asked to, so these tests would prove nothing");
    working();
    let direct = Command::new("git").current_dir(&repo.dir).args(["show-ref", "--verify", "--quiet", "refs/heads/main"]).output().unwrap();
    assert_eq!(direct.status.code(), Some(0));
}

#[test]
fn a_git_that_fails_to_check_the_base_is_reported_and_is_not_no_such_branch() {
    let _lock = setup();
    let mut repo = Repo::new("base-check");
    let agent = repo.worktree("base-check-a", "wo-3030");
    fail_when_arguments_contain("show-ref");
    let err = review_changes(&agent, "main").expect_err("show-ref fails");
    working();
    assert_eq!(said(&err), "git failed: injected failure");
}

#[test]
fn a_git_that_fails_to_look_for_main_or_master_is_reported_and_is_not_no_default_base() {
    let _lock = setup();
    let repo = Repo::new("default-main");
    fail_when_arguments_contain("show-ref");
    let err = worktrees(&repo.dir).expect_err("show-ref fails");
    working();
    assert_eq!(said(&err), "git failed: injected failure");
}

#[test]
fn a_git_that_fails_to_look_for_the_local_branch_a_remotes_head_names_is_reported() {
    let _lock = setup();
    let repo = Repo::new("remote-local");
    repo.git(&["branch", "develop"]);
    repo.git(&["update-ref", "refs/remotes/origin/develop", "HEAD"]);
    repo.git(&["symbolic-ref", "refs/remotes/origin/HEAD", "refs/remotes/origin/develop"]);
    fail_when_arguments_contain("refs/heads/develop");
    let err = worktrees(&repo.dir).expect_err("the look for the local branch fails");
    working();
    assert_eq!(said(&err), "git failed: injected failure");
}

#[test]
fn a_git_that_fails_to_look_for_the_remote_tracking_branch_a_remotes_head_names_is_reported() {
    let _lock = setup();
    let repo = Repo::new("remote-tracking");
    repo.git(&["update-ref", "refs/remotes/origin/develop", "HEAD"]);
    repo.git(&["symbolic-ref", "refs/remotes/origin/HEAD", "refs/remotes/origin/develop"]);
    // there is no local `develop`, so the first look says no and the second is the one that fails
    fail_when_arguments_contain("refs/remotes/origin/develop");
    let err = worktrees(&repo.dir).expect_err("the look for the remote-tracking branch fails");
    working();
    assert_eq!(said(&err), "git failed: injected failure");
}

#[test]
fn a_git_that_fails_to_read_a_remotes_head_is_reported_and_is_not_no_remote_head() {
    let _lock = setup();
    let repo = Repo::new("remote-head-read");
    fail_when_arguments_contain("%09%(symref)");
    let err = worktrees(&repo.dir).expect_err("the read of the remotes' heads fails");
    working();
    assert_eq!(said(&err), "git failed: injected failure");
}

#[test]
fn a_git_that_fails_to_say_whether_the_repository_is_shallow_is_reported_and_is_not_no_shared_history() {
    let _lock = setup();
    let repo = Repo::new("shallow-check");
    // an unrelated history, so that merge-base finds nothing and the review asks whether the clone is shallow
    let orphan = std::env::temp_dir().join(format!("git-review-fail-{}-shallow-check-wt", std::process::id()));
    force_remove(&orphan);
    repo.git(&["worktree", "add", "-q", "--detach", &orphan.to_string_lossy()]);
    git_in(&orphan, &["checkout", "-q", "--orphan", "orphan"]);
    git_in(&orphan, &["rm", "-rf", "-q", "."]);
    std::fs::write(orphan.join("o.txt"), "o\n").unwrap();
    git_in(&orphan, &["add", "-A"]);
    git_in(&orphan, &["commit", "-q", "-m", "unrelated"]);
    // control: with the question answered, the message is the plain one
    let plain = review_changes(&orphan, "main").expect_err("no shared history");
    assert_eq!(said(&plain), "this branch and the base share no history, so there is nothing to compare");
    fail_when_arguments_contain("--is-shallow-repository");
    let err = review_changes(&orphan, "main").expect_err("the shallow check fails");
    working();
    force_remove(&orphan);
    assert_eq!(said(&err), "git failed: injected failure");
}

#[test]
fn a_git_that_fails_to_read_the_head_commit_is_reported_and_is_not_no_commit_yet() {
    let _lock = setup();
    let mut repo = Repo::new("head-read");
    let agent = repo.worktree("head-read-a", "wo-3131");
    // exit 2 is neither "found" (0) nor "no such revision" (1)
    fail_when_arguments_contain("HEAD^{commit}");
    let err = review_changes(&agent, "main").expect_err("the read of HEAD fails");
    working();
    assert_eq!(said(&err), "git failed: injected failure");
}

#[test]
fn a_git_that_fails_to_list_the_branches_is_reported_and_is_not_an_empty_list() {
    let _lock = setup();
    let repo = Repo::new("branch-list");
    // the list of branches a base can be chosen from is the one `for-each-ref` that names both refs/heads and refs/remotes
    fail_when_arguments_contain("refs/heads refs/remotes");
    let err = worktrees(&repo.dir).expect_err("the branch list fails");
    working();
    assert_eq!(said(&err), "git failed: injected failure");
}

#[test]
fn a_git_that_fails_to_list_the_worktrees_is_reported_and_is_not_taken_for_an_old_git() {
    let _lock = setup();
    let repo = Repo::new("worktree-list");
    // a failure that does not say it does not know the switch must not be read as an old git and tried again without it
    fail_when_arguments_contain("worktree list");
    let err = worktrees(&repo.dir).expect_err("the worktree list fails");
    working();
    assert_eq!(said(&err), "git failed: injected failure");
}

#[test]
fn a_git_that_fails_to_say_why_head_cannot_be_read_is_reported_and_is_not_no_commit_yet() {
    let _lock = setup();
    let repo = Repo::new("head-why");
    let orphan = std::env::temp_dir().join(format!("git-review-fail-{}-head-why-wt", std::process::id()));
    force_remove(&orphan);
    repo.git(&["worktree", "add", "-q", "--detach", &orphan.to_string_lossy()]);
    git_in(&orphan, &["checkout", "-q", "--orphan", "unborn"]);
    git_in(&orphan, &["rm", "-rf", "-q", "."]);
    // control: with git answering, the branch is unborn
    let plain = review_changes(&orphan, "main").expect_err("no commit yet");
    assert_eq!(said(&plain), "this worktree has no commit yet, so there is nothing to compare");
    // the question asked of git is `git log -1`
    fail_when_arguments_contain("log -1");
    let err = review_changes(&orphan, "main").expect_err("the question about HEAD fails");
    working();
    force_remove(&orphan);
    assert_eq!(said(&err), "git failed: injected failure");
}

#[test]
fn a_head_git_says_it_cannot_name_but_can_list_is_reported_and_is_not_taken_for_a_commit() {
    let _lock = setup();
    let mut repo = Repo::new("head-contradiction");
    let agent = repo.worktree("head-contradiction-a", "wo-3232");
    // exit 1 is `rev-parse` saying there is no such revision; `git log` then lists the commit anyway
    fail_with_code_when_arguments_contain(1, "HEAD^{commit}");
    let err = review_changes(&agent, "main").expect_err("git contradicts itself");
    working();
    assert_eq!(said(&err), "git failed: git could not name this worktree's HEAD commit and did not say why");
}

#[test]
fn a_merge_base_that_complains_with_exit_1_is_reported_and_is_not_no_shared_history() {
    let _lock = setup();
    let mut repo = Repo::new("merge-base-complaint");
    let agent = repo.worktree("merge-base-complaint-a", "wo-3333");
    // git says 1 for "no common ancestor", and also 1 when it cannot read a commit it needs: with a complaint it is the latter
    fail_with_code_when_arguments_contain(1, "merge-base");
    let err = review_changes(&agent, "main").expect_err("merge-base fails");
    working();
    assert_eq!(said(&err), "git failed: injected failure");
}

#[test]
fn a_repositorys_signature_checking_runs_no_program_when_git_is_asked_why_head_cannot_be_read() {
    let _lock = setup();
    let mut repo = Repo::new("signature");
    let agent = repo.worktree("signature-a", "wo-3434");
    let marker = std::env::temp_dir().join(format!("git-review-gpg-marker-{}", std::process::id()));
    let _ = std::fs::remove_file(&marker);
    std::env::set_var("DC_TRAP_MARKER", &marker);
    let trap = TRAP_PATH.get().expect("the trap program is built by setup").display().to_string().replace('\\', "/");
    // a HEAD commit with a (bogus) signature, and a configuration that asks `git log` to check signatures with a program
    let tree = git_in(&agent, &["rev-parse", "HEAD^{tree}"]).trim().to_string();
    let parent = git_in(&agent, &["rev-parse", "HEAD"]).trim().to_string();
    let body = format!(
        "tree {tree}\nparent {parent}\nauthor T <t@example.com> 1700000000 +0000\ncommitter T <t@example.com> 1700000000 +0000\ngpgsig -----BEGIN PGP SIGNATURE-----\n bogus\n -----END PGP SIGNATURE-----\n\nsigned\n"
    );
    let object = std::env::temp_dir().join(format!("git-review-gpg-object-{}", std::process::id()));
    std::fs::write(&object, body).unwrap();
    let signed = git_in(&agent, &["hash-object", "-t", "commit", "-w", &object.to_string_lossy()]).trim().to_string();
    git_in(&agent, &["update-ref", "refs/heads/wo-3434", &signed]);
    repo.git(&["config", "log.showSignature", "true"]);
    repo.git(&["config", "gpg.program", &trap]);
    // the control: plain `git log` with that configuration does run the program, so the marker below could have appeared
    git_in(&agent, &["log", "-1", "--format=%H"]);
    assert!(marker.exists(), "plain git did not run the signature program, so this test would prove nothing");
    let _ = std::fs::remove_file(&marker);
    // git is made to say there is no such revision, so the review asks it why with `git log`
    fail_with_code_when_arguments_contain(1, "HEAD^{commit}");
    let err = review_changes(&agent, "main").expect_err("git contradicts itself");
    working();
    let ran = marker.exists();
    let _ = std::fs::remove_file(&marker);
    let _ = std::fs::remove_file(&object);
    assert_eq!(said(&err), "git failed: git could not name this worktree's HEAD commit and did not say why");
    assert!(!ran, "a program the repository's configuration names for checking signatures was run");
}

#[test]
fn a_merge_base_that_says_it_could_not_read_a_commit_is_a_failure_and_one_that_makes_a_remark_is_not() {
    let _lock = setup();
    let mut repo = Repo::new("merge-base-words");
    let agent = repo.worktree("merge-base-words-a", "wo-3535");
    fail_with_code_and_message_when_arguments_contain(1, "error: Could not read 1234abcd", "merge-base");
    let damaged = review_changes(&agent, "main").expect_err("merge-base could not read a commit");
    // a remark about grafts, or a commit-graph file git ignores, does not change an exit 1 that means no common ancestor
    fail_with_code_and_message_when_arguments_contain(1, "hint: Support for <GIT_DIR>/info/grafts is deprecated", "merge-base");
    let remark = review_changes(&agent, "main").expect_err("merge-base finds no common ancestor");
    working();
    assert_eq!(said(&damaged), "git failed: error: Could not read 1234abcd");
    assert_eq!(said(&remark), "this branch and the base share no history, so there is nothing to compare");
}

#[test]
fn a_partial_clone_made_by_git_clone_is_never_fetched_into_by_a_review_with_a_program_the_repository_names() {
    let _lock = setup();
    let version = git_in(&std::env::temp_dir(), &["--version"]);
    // the origin: a base, and a branch that changes a file and adds one
    let origin = Repo::new("lazy-origin");
    origin.git(&["config", "uploadpack.allowFilter", "true"]);
    origin.git(&["config", "uploadpack.allowAnySHA1InWant", "true"]);
    origin.git(&["checkout", "-q", "-b", "wo-lazy"]);
    std::fs::write(origin.dir.join("a.txt"), "the branch's line\nand more\n").unwrap();
    std::fs::write(origin.dir.join("new.txt"), "new\n").unwrap();
    origin.git(&["add", "-A"]);
    origin.git(&["commit", "-q", "-m", "branch work"]);
    origin.git(&["checkout", "-q", "main"]);
    let slashed = origin.dir.display().to_string().replace('\\', "/");
    let url = if slashed.starts_with('/') { format!("file://{slashed}") } else { format!("file:///{slashed}") };
    let dest = std::env::temp_dir().join(format!("git-review-fail-{}-lazy-dest", std::process::id()));
    force_remove(&dest);
    git_in(&std::env::temp_dir(), &["clone", "-q", "--filter=blob:none", "--no-checkout", &url, &dest.to_string_lossy()]);
    // what `git clone` itself wrote is what the review must recognise: nothing here sets the key by hand
    let written = git_in(&dest, &["config", "--get-regexp", "^remote\\..*\\.promisor$"]);
    assert!(!written.trim().is_empty(), "git clone --filter did not mark the remote as a promisor, so this test would prove nothing");
    git_in(&dest, &["branch", "wo-lazy", "origin/wo-lazy"]);
    git_in(&dest, &["symbolic-ref", "HEAD", "refs/heads/wo-lazy"]);
    // from now on the remote is somewhere git would reach with a program the repository names
    let marker = std::env::temp_dir().join(format!("git-review-lazy-marker-{}", std::process::id()));
    let _ = std::fs::remove_file(&marker);
    std::env::set_var("DC_TRAP_MARKER", &marker);
    let trap = TRAP_PATH.get().expect("the trap program is built by setup").display().to_string().replace('\\', "/");
    git_in(&dest, &["config", "remote.origin.url", "ssh://trap@invalid.example/x"]);
    git_in(&dest, &["config", "core.sshCommand", &trap]);
    // the control: plain git, asked for the numbers of the branch's changes, lazy-fetches and so runs the program
    let _ = Command::new("git").current_dir(&dest).args(["diff", "--numstat", "origin/main", "HEAD"]).env("GIT_TERMINAL_PROMPT", "0").output().unwrap();
    assert!(marker.exists(), "plain git did not run the program the repository names, so this test would prove nothing");
    let _ = std::fs::remove_file(&marker);
    let outcome = review_changes(&dest, "origin/main");
    let ran = marker.exists();
    let _ = std::fs::remove_file(&marker);
    force_remove(&dest);
    assert!(!ran, "the review fetched objects with a program the repository names: {outcome:?}");
    if dream_command_lib::commands::git::git_stops_lazy_fetch(&version) {
        // this git honours GIT_NO_LAZY_FETCH: the review reads what the clone has and git says what it lacks
        assert!(outcome.is_err() || outcome.as_ref().is_ok_and(|c| !c.files.is_empty()), "{outcome:?}");
    } else {
        // this git does not: the review refuses the partial clone, in words
        let said_refusal = outcome.expect_err("refused on a git that cannot be told not to lazy-fetch").to_string();
        assert!(said_refusal.starts_with("This repository is a partial clone, and this git (older than 2.45)"), "{said_refusal}");
    }
}
#[test]
fn a_partial_clone_is_refused_on_a_git_that_cannot_be_told_not_to_fetch_and_read_on_one_that_can() {
    let _lock = setup();
    // a partial clone as `git clone --filter` writes it, and as the extension spells it
    for (tag, keys) in [("promisor", vec![("remote.origin.promisor", "true")]), ("extension", vec![("core.repositoryformatversion", "1"), ("extensions.partialclone", "origin")])] {
        let mut repo = Repo::new(&format!("partial-refusal-{tag}"));
        let agent = repo.worktree(&format!("partial-refusal-{tag}-a"), &format!("wo-36{tag}"));
        std::fs::write(agent.join("x.txt"), "x\n").unwrap();
        git_in(&agent, &["add", "-A"]);
        git_in(&agent, &["commit", "-q", "-m", "agent work"]);
        for (key, value) in keys {
            repo.git(&["config", key, value]);
        }
        let head = git_in(&agent, &["rev-parse", "HEAD"]);
        // a git that answers `--version` as 2.39 or 2.44 does cannot be told not to lazy-fetch: refused, in words
        for old in ["git version 2.39.5", "git version 2.43.0", "git version 2.44.0", "git version 2.44.4"] {
            std::env::set_var("DC_FAKE_VERSION", old);
            let refused = review_changes(&agent, "main").expect_err("refused on an old git");
            assert!(said(&refused).starts_with("This repository is a partial clone, and this git (older than 2.45)"), "{tag} {old}: {}", said(&refused));
            let refused = dream_command_lib::commands::git::review_diff(&agent, "main", head.trim(), "x.txt").expect_err("refused on an old git");
            assert!(said(&refused).starts_with("This repository is a partial clone"), "{tag} {old}: {}", said(&refused));
        }
        // one that answers as 2.45 or later does can: read
        for new in ["git version 2.45.0", "git version 2.55.0.windows.3"] {
            std::env::set_var("DC_FAKE_VERSION", new);
            let read = review_changes(&agent, "main").expect("read on a git that honours GIT_NO_LAZY_FETCH");
            assert_eq!(read.files.len(), 1, "{tag} {new}");
        }
        working();
    }
    // and a repository that is not a partial clone is read on any git
    let plain = Repo::new("partial-refusal-plain");
    std::env::set_var("DC_FAKE_VERSION", "git version 2.15.0");
    let ok = review_changes(&plain.dir, "main");
    working();
    assert!(ok.is_ok(), "{ok:?}");
    // a remote that is not a promisor does not make a partial clone
    let not = Repo::new("partial-refusal-not");
    not.git(&["config", "remote.origin.promisor", "false"]);
    std::env::set_var("DC_FAKE_VERSION", "git version 2.15.0");
    let ok = review_changes(&not.dir, "main");
    working();
    assert!(ok.is_ok(), "{ok:?}");
}
