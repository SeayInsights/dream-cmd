//! Where an editing session works, and the check the project already configured.
//!
//! A profile that allows file edits gets a detached git worktree under the project.
//! The gate's writable root is that worktree. Reviewer and Research stay in the project
//! folder. A missing git repository, or a worktree git refuses, keeps the project folder.
//!
//! The check command is the first line of `DREAM_COMMAND_CHECK` in the project, read once
//! when the session starts. Nothing is invented when that file is absent. The model does
//! not grade the run: the exit code is the result.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use crate::process_tree::ProcessTree;

pub const CHECK_FILE: &str = "DREAM_COMMAND_CHECK";
pub const CHECK_TIMEOUT: Duration = Duration::from_secs(120);
const MAX_CHECK_BYTES: usize = 4_000;
const MAX_DIFF_BYTES: usize = 64 * 1024;

/// The first command line in `DREAM_COMMAND_CHECK`, or none when the file is absent or blank.
pub fn freeze_check(project: &Path) -> Option<String> {
    let text = std::fs::read_to_string(project.join(CHECK_FILE)).ok()?;
    let line = text.lines().map(str::trim).find(|line| !line.is_empty() && !line.starts_with('#'))?;
    if line.len() > MAX_CHECK_BYTES || line.chars().any(|c| c.is_control()) {
        log::warn!("the check command in {} was not kept: it is empty of a usable line", CHECK_FILE);
        return None;
    }
    Some(line.to_string())
}

/// A detached worktree for one editing session. The project folder is unchanged on failure.
pub fn prepare_edit_folder(project: &Path, session_id: &str) -> Result<PathBuf, String> {
    if session_id.is_empty() || session_id.contains(['/', '\\', '.']) || session_id.contains("..") {
        return Err("the session id cannot be a worktree path".into());
    }
    if git(project, &["rev-parse", "--is-inside-work-tree"]).map(|out| String::from_utf8_lossy(&out.stdout).trim() != "true").unwrap_or(true) {
        return Err("the project is not a git work tree".into());
    }
    exclude_sessions(project)?;
    let path = project.join(".dream-command").join("sessions").join(session_id);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let path_text = path.to_str().ok_or("the worktree path is not text")?;
    let added = git(project, &["worktree", "add", "--detach", path_text])?;
    if !added.status.success() {
        return Err(format!("git worktree add failed: {}", String::from_utf8_lossy(&added.stderr).trim()));
    }
    Ok(path)
}

/// An editing session's folder is `<project>/.dream-command/sessions/<session id>`.
/// Both paths must already be the canonical folder. A shared prefix or another project's worktree is not this one.
pub fn is_editing_worktree(session: &Path, project: &Path) -> bool {
    let Some(id) = session.file_name() else { return false };
    let id = id.to_string_lossy();
    if id.is_empty() || id.contains(['/', '\\', '.']) {
        return false;
    }
    let Some(sessions) = session.parent() else { return false };
    if sessions.file_name() != Some(std::ffi::OsStr::new("sessions")) {
        return false;
    }
    let Some(dream) = sessions.parent() else { return false };
    if dream.file_name() != Some(std::ffi::OsStr::new(".dream-command")) {
        return false;
    }
    dream.parent() == Some(project)
}

/// The session is working in the project folder, or in that project's editing worktree.
pub fn same_project_folder(session_cwd: &Path, project: &Path) -> bool {
    let Ok(session) = std::fs::canonicalize(session_cwd) else { return false };
    let Ok(project) = std::fs::canonicalize(project) else { return false };
    session.is_dir() && project.is_dir() && (session == project || is_editing_worktree(&session, &project))
}

fn exclude_sessions(project: &Path) -> Result<(), String> {
    let listed = git(project, &["rev-parse", "--git-path", "info/exclude"])?;
    if !listed.status.success() {
        return Err(format!("git could not name info/exclude: {}", String::from_utf8_lossy(&listed.stderr).trim()));
    }
    let relative = String::from_utf8_lossy(&listed.stdout).trim().to_string();
    if relative.is_empty() {
        return Err("git named an empty exclude path".into());
    }
    let path = {
        let candidate = PathBuf::from(&relative);
        if candidate.is_absolute() { candidate } else { project.join(candidate) }
    };
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let existing = std::fs::read_to_string(&path).unwrap_or_default();
    if existing.lines().any(|line| line.trim() == ".dream-command/") {
        return Ok(());
    }
    let mut next = existing;
    if !next.is_empty() && !next.ends_with('\n') {
        next.push('\n');
    }
    next.push_str(".dream-command/\n");
    std::fs::write(&path, next).map_err(|e| e.to_string())
}

/// Runs the frozen command in `cwd`. The exit code is the command's. A timeout kills the tree.
pub fn run_check(cwd: &Path, command: &str, timeout: Duration) -> CheckResult {
    let mut child_command = shell(command);
    child_command.current_dir(cwd).stdin(std::process::Stdio::null());
    ProcessTree::prepare(&mut child_command);
    let mut child = match child_command.spawn() {
        Ok(child) => child,
        Err(error) => {
            log::warn!("the check command did not start: {error}");
            return CheckResult { exit_code: None, timed_out: false };
        }
    };
    let tree = ProcessTree::adopt(&child);
    let started = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return CheckResult { exit_code: status.code(), timed_out: false },
            Ok(None) if started.elapsed() >= timeout => {
                tree.kill();
                let _ = child.kill();
                let _ = child.wait();
                return CheckResult { exit_code: None, timed_out: true };
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(error) => {
                log::warn!("the check command could not be waited on: {error}");
                tree.kill();
                let _ = child.kill();
                return CheckResult { exit_code: None, timed_out: false };
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CheckResult {
    pub exit_code: Option<i32>,
    pub timed_out: bool,
}

fn shell(command: &str) -> Command {
    #[cfg(windows)]
    {
        let mut cmd = Command::new("cmd");
        cmd.args(["/C", command]);
        cmd
    }
    #[cfg(not(windows))]
    {
        let mut cmd = Command::new("sh");
        cmd.args(["-c", command]);
        cmd
    }
}

fn git(cwd: &Path, args: &[&str]) -> Result<std::process::Output, String> {
    Command::new("git").args(args).current_dir(cwd).output().map_err(|e| e.to_string())
}

/// The diff and untracked names a reviewer can read. Cut at 64 KiB. Not a transcript.
pub fn review_diff(cwd: &Path) -> String {
    let mut text = String::new();
    if let Ok(out) = git(cwd, &["diff", "HEAD"]) {
        text.push_str(&String::from_utf8_lossy(&out.stdout));
    }
    if let Ok(out) = git(cwd, &["ls-files", "--others", "--exclude-standard"]) {
        let names = String::from_utf8_lossy(&out.stdout);
        if !names.trim().is_empty() {
            text.push_str("\nUntracked files:\n");
            text.push_str(&names);
        }
    }
    if text.len() > MAX_DIFF_BYTES {
        let mut end = MAX_DIFF_BYTES;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
        text.push_str("\n[cut]\n");
    }
    text
}

/// A review prompt made of the assignment, the diff, and the check. It has no place for a transcript.
pub fn review_packet(task: Option<&str>, diff: &str, check_exit: Option<i32>, check_timed_out: bool) -> String {
    let check = if check_timed_out {
        "the check timed out and has no exit code".to_string()
    } else {
        match check_exit {
            Some(code) => format!("the check exited {code}"),
            None => "no check command was configured".to_string(),
        }
    };
    let assignment = task.filter(|text| !text.is_empty()).unwrap_or("none");
    let shown = if diff.trim().is_empty() { "no diff" } else { diff };
    format!(
        "Review this change under the Reviewer profile. You are not the builder. This packet is the assignment, the diff, and the check result. It is not the builder's transcript.\n\nAssignment:\n{assignment}\n\nCheck:\n{check}\n\nDiff:\n{shown}\n"
    )
}

/// Another registered provider, so the reviewer is not the builder. None when only one is registered.
pub fn reviewer_backend(worker: &str, available: &[String]) -> Option<String> {
    available.iter().find(|backend| backend.as_str() != worker).cloned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo() -> PathBuf {
        let root = std::env::temp_dir().join(format!("dc-session-room-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
        std::fs::create_dir_all(&root).unwrap();
        assert!(git(&root, &["init"]).unwrap().status.success());
        std::fs::write(root.join("README"), "hello\n").unwrap();
        assert!(git(&root, &["add", "README"]).unwrap().status.success());
        let mut commit = Command::new("git");
        commit.args(["-c", "user.name=SeayInsights", "-c", "user.email=256447930+SeayInsights@users.noreply.github.com", "commit", "-m", "start"]);
        commit.current_dir(&root);
        assert!(commit.output().unwrap().status.success(), "the fixture commit has to exist");
        root
    }

    #[test]
    fn an_editing_session_gets_a_worktree_and_the_check_is_frozen() {
        let root = repo();
        std::fs::write(root.join(CHECK_FILE), "# comment\n  cargo test --lib usage::  \nignored\n").unwrap();
        assert_eq!(freeze_check(&root).as_deref(), Some("cargo test --lib usage::"));
        let session = prepare_edit_folder(&root, "s1").unwrap();
        assert!(session.ends_with(Path::new(".dream-command").join("sessions").join("s1")));
        assert!(session.join("README").is_file());
        let exclude = git(&root, &["rev-parse", "--git-path", "info/exclude"]).unwrap();
        let exclude_path = PathBuf::from(String::from_utf8_lossy(&exclude.stdout).trim());
        let exclude_path = if exclude_path.is_absolute() { exclude_path } else { root.join(exclude_path) };
        let text = std::fs::read_to_string(exclude_path).unwrap();
        assert!(text.lines().any(|line| line.trim() == ".dream-command/"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_missing_check_file_is_not_a_command_and_the_configured_one_returns_its_exit() {
        let root = std::env::temp_dir().join(format!("dc-check-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        assert_eq!(freeze_check(&root), None);
        let result = run_check(&root, "exit 3", Duration::from_secs(10));
        assert_eq!(result, CheckResult { exit_code: Some(3), timed_out: false });
        let slow = if cfg!(windows) { "ping -n 4 127.0.0.1" } else { "sleep 2" };
        let result = run_check(&root, slow, Duration::from_millis(200));
        assert!(result.timed_out, "{result:?}");
        assert_eq!(result.exit_code, None);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_review_packet_is_the_assignment_the_diff_and_the_check() {
        let packet = review_packet(Some("fix the read"), "diff --git a/a b/a\n", Some(1), false);
        assert!(packet.contains("fix the read"));
        assert!(packet.contains("the check exited 1"));
        assert!(packet.contains("not the builder's transcript"));
        assert!(!packet.contains("I changed the file by"));
        assert_eq!(reviewer_backend("claude", &["claude".into(), "grok".into()]).as_deref(), Some("grok"));
        assert_eq!(reviewer_backend("claude", &["claude".into()]), None);
    }
}
