//! What the Git panel changes in a repository: stage, unstage, discard, commit, make a branch, read the history, and push
//! (work order 32f45a11). Each is one git command with the same protections as the reads (`base_command`: no hook runs, no
//! repository-named filter or fsmonitor program, no prompt for a password, paths are names and never options), so a repository
//! cannot start a program through them. A hook the owner relies on (a pre-commit check) does not run from here, and the panel
//! says so.
//!
//! Push is the one that leaves the computer, so it is guarded in this code and not only by a question in the window: it pushes
//! the branch that is checked out, and only when it is the branch the page named; the default branch needs a second yes; it
//! never forces, so a push that would overwrite work on the remote fails there; and a detached head has nothing to push.

use std::path::Path;
use std::time::Duration;

use serde::Serialize;

use super::{base_command, check_dir, check_path, execute, failure, run, toplevel, GitError, Output};

const WRITE_LIMIT: usize = 256 * 1024;
/// A push waits on the network, and a clone of the remote's work can be large.
const PUSH_TIMEOUT: Duration = Duration::from_secs(120);
const MAX_MESSAGE_BYTES: usize = 10_000;
const MAX_LOG: usize = 200;
/// The branches a push of which needs a second yes.
const DEFAULT_BRANCHES: [&str; 2] = ["main", "master"];

fn said(words: impl Into<String>) -> GitError {
    GitError::Said(words.into())
}

/// Runs git at the top of the repository that holds `repo` and fails with what git said when it exits non-zero.
fn must(repo: &Path, args: &[&str]) -> Result<(Output, std::path::PathBuf), GitError> {
    let root = toplevel(repo)?;
    let out = run(&root, args, WRITE_LIMIT)?;
    if out.code != Some(0) {
        return Err(failure(&out, &root));
    }
    Ok((out, root))
}

fn text(out: &Output) -> String {
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

fn checked(paths: &[String]) -> Result<(), GitError> {
    if paths.is_empty() {
        return Err(said("no file was named"));
    }
    paths.iter().try_for_each(|p| check_path(p))
}

fn has_head(root: &Path) -> Result<bool, GitError> {
    Ok(run(root, &["rev-parse", "--verify", "-q", "HEAD"], 1024)?.code == Some(0))
}

/// Puts the changes of these files in the index, deletions included.
pub fn stage(repo: &Path, paths: &[String]) -> Result<(), GitError> {
    checked(paths)?;
    let mut args = vec!["add", "-A", "--"];
    args.extend(paths.iter().map(String::as_str));
    must(repo, &args).map(|_| ())
}

/// Takes these files out of the index and leaves the files as they are.
pub fn unstage(repo: &Path, paths: &[String]) -> Result<(), GitError> {
    checked(paths)?;
    let root = toplevel(repo)?;
    let mut args = if has_head(&root)? { vec!["restore", "--staged", "--"] } else { vec!["rm", "--cached", "-r", "-q", "--"] };
    args.extend(paths.iter().map(String::as_str));
    must(&root, &args).map(|_| ())
}

/// Throws one file's changes away: a tracked file goes back to the last commit (staged and unstaged changes both), an untracked
/// file or folder is deleted. The window asks first. Only the path named is touched.
pub fn discard(repo: &Path, path: &str) -> Result<(), GitError> {
    check_path(path)?;
    let root = toplevel(repo)?;
    let tracked = run(&root, &["ls-files", "--error-unmatch", "--", path], 1024)?.code == Some(0);
    if tracked {
        if !has_head(&root)? {
            return Err(said("this file has never been committed, so there is nothing to go back to"));
        }
        must(&root, &["restore", "--source=HEAD", "--staged", "--worktree", "--", path]).map(|_| ())
    } else {
        must(&root, &["clean", "-f", "-d", "--", path]).map(|_| ())
    }
}

/// Commits what is staged. Returns the short hash of the new commit.
pub fn commit(repo: &Path, message: &str) -> Result<String, GitError> {
    let message = message.trim();
    if message.is_empty() {
        return Err(said("a commit needs a message"));
    }
    if message.len() > MAX_MESSAGE_BYTES || message.contains('\0') {
        return Err(said(format!("a commit message is text of at most {MAX_MESSAGE_BYTES} bytes")));
    }
    let root = toplevel(repo)?;
    // `diff --cached --quiet` exits 1 when something is staged, 0 when nothing is
    if run(&root, &["diff", "--cached", "--quiet"], 1024)?.code == Some(0) && has_head(&root)? {
        return Err(said("nothing is staged: stage the files to commit first"));
    }
    must(&root, &["commit", "-m", message])?;
    must(&root, &["rev-parse", "--short", "HEAD"]).map(|(out, _)| text(&out))
}

/// Makes a branch at the current commit and switches to it. The name must be one git accepts.
pub fn branch_create(repo: &Path, name: &str) -> Result<(), GitError> {
    let name = name.trim();
    let root = toplevel(repo)?;
    if name.is_empty() || name.starts_with('-') || run(&root, &["check-ref-format", "--branch", name], 1024)?.code != Some(0) {
        return Err(said(format!("{name:?} is not a branch name git accepts")));
    }
    must(&root, &["switch", "-c", name]).map(|_| ())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitLine {
    pub hash: String,
    pub short: String,
    pub author: String,
    /// Seconds since the epoch, as git records it.
    pub at: i64,
    pub subject: String,
}

/// The newest commits of the checked-out branch, newest first.
pub fn history(repo: &Path, limit: usize) -> Result<Vec<CommitLine>, GitError> {
    let limit = limit.clamp(1, MAX_LOG).to_string();
    let root = toplevel(repo)?;
    if !has_head(&root)? {
        return Ok(Vec::new());
    }
    let (out, _) = must(&root, &["log", "-n", &limit, "--format=%H%x1f%h%x1f%an%x1f%at%x1f%s"])?;
    Ok(text(&out)
        .lines()
        .filter_map(|line| {
            let mut parts = line.split('\x1f');
            Some(CommitLine { hash: parts.next()?.to_string(), short: parts.next()?.to_string(), author: parts.next()?.to_string(), at: parts.next()?.parse().ok()?, subject: parts.next()?.to_string() })
        })
        .collect())
}

/// Pushes the branch that is checked out, when it is `branch`. With no upstream it is pushed to `origin` and set as the upstream.
/// Never forces. The default branch is pushed only with `allow_default`, which the window sends after a second question.
pub fn push(repo: &Path, branch: &str, allow_default: bool) -> Result<String, GitError> {
    let root = toplevel(repo)?;
    let current = run(&root, &["symbolic-ref", "--short", "-q", "HEAD"], 1024)?;
    if current.code != Some(0) {
        return Err(said("no branch is checked out, so there is nothing to push"));
    }
    let current = text(&current);
    if current != branch {
        return Err(said(format!("the branch checked out is {current:?}, not {branch:?}: nothing was pushed")));
    }
    if DEFAULT_BRANCHES.contains(&current.as_str()) && !allow_default {
        return Err(said(format!("{current:?} is the default branch: pushing it needs a second confirmation, and nothing was pushed")));
    }
    let upstream = run(&root, &["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{upstream}"], 1024)?.code == Some(0);
    let mut command = base_command(&root, &[]);
    if upstream {
        command.args(["push"]);
    } else {
        if run(&root, &["remote", "get-url", "origin"], 1024)?.code != Some(0) {
            return Err(said("this repository has no remote named origin to push to"));
        }
        command.args(["push", "--set-upstream", "origin", &current]);
    }
    // A push is the one command that needs a transport. The reads forbid every one; this allows the ones git does by default.
    command.env_remove("GIT_ALLOW_PROTOCOL");
    check_dir(&root)?;
    let out = execute(command, WRITE_LIMIT, Duration::from_secs(5), PUSH_TIMEOUT)?;
    if out.code != Some(0) {
        return Err(failure(&out, &root));
    }
    // git prints the result of a push on stderr
    let words = if out.stderr.trim().is_empty() { format!("pushed {current}") } else { out.stderr.trim().to_string() };
    Ok(words)
}

// ---- the commands the webview calls ------------------------------------------------------------------

macro_rules! blocking {
    ($name:expr, $body:expr) => {
        tauri::async_runtime::spawn_blocking($body)
            .await
            .map_err(|e| format!("{} did not finish: {e}", $name))?
            .map_err(|e: GitError| e.to_string())
    };
}

#[tauri::command]
pub async fn git_stage(repo: String, paths: Vec<String>) -> Result<(), String> {
    blocking!("git stage", move || stage(Path::new(&repo), &paths))
}

#[tauri::command]
pub async fn git_unstage(repo: String, paths: Vec<String>) -> Result<(), String> {
    blocking!("git unstage", move || unstage(Path::new(&repo), &paths))
}

/// Throws one file's changes away. The window asks the owner first.
#[tauri::command]
pub async fn git_discard(repo: String, path: String) -> Result<(), String> {
    blocking!("git discard", move || discard(Path::new(&repo), &path))
}

#[tauri::command]
pub async fn git_commit(repo: String, message: String) -> Result<String, String> {
    blocking!("git commit", move || commit(Path::new(&repo), &message))
}

#[tauri::command]
pub async fn git_branch_create(repo: String, name: String) -> Result<(), String> {
    blocking!("git branch", move || branch_create(Path::new(&repo), &name))
}

#[tauri::command]
pub async fn git_history(repo: String, limit: usize) -> Result<Vec<CommitLine>, String> {
    blocking!("git log", move || history(Path::new(&repo), limit))
}

/// Pushes the checked-out branch, named by the window, after the owner confirmed. See `push` for what it refuses.
#[tauri::command]
pub async fn git_push(repo: String, branch: String, allow_default: bool) -> Result<String, String> {
    blocking!("git push", move || push(Path::new(&repo), &branch, allow_default))
}
