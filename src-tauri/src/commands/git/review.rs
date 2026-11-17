//! Reviewing what a worktree's branch changed against a base, before anything merges (spec FR-011, ADR 0004).
//!
//! The three reads here are the git panel's (`super`): the same hardened way of starting git (no hook, no
//! fsmonitor, no external diff, no textconv, literal pathspecs, an output cap and a time limit), and the same shapes
//! where they fit. They differ in what is compared. The panel shows the working tree against the index; this
//! compares two commits, the merge-base of the base and the worktree's HEAD against that HEAD, so it shows what the
//! branch added and not what the base has moved on to since. Comparing two commits runs no filter, so there is
//! nothing to override or trust.
//!
//! What this does not show is said, not hidden: files changed but not committed in the worktree are counted and not
//! listed, and a rename is two lines (a deletion and an addition), as in the panel's diffs.

use std::path::Path;

use serde::Serialize;

use super::{
    check_dir, check_path, cut_text, failure, is_binary, run, status, toplevel, GitDiff, GitError, MAX_DIFF_BYTES, MAX_FILES,
};

/// The most branches returned in the base list; the response says when there were more.
pub const MAX_BRANCHES: usize = 1000;
/// The most worktrees returned.
pub const MAX_WORKTREES: usize = 500;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitWorktree {
    /// The directory of the worktree, as git prints it.
    pub path: String,
    /// The commit it is on; absent for a bare repository entry.
    pub head: Option<String>,
    /// The branch checked out, without `refs/heads/`; absent when the head is detached.
    pub branch: Option<String>,
    pub detached: bool,
    pub bare: bool,
    /// The first entry git lists: the repository's own working tree, not one added with `git worktree add`.
    pub main: bool,
    pub locked: bool,
    /// Git says its directory is missing, so `git worktree prune` would remove it.
    pub prunable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitWorktrees {
    pub worktrees: Vec<GitWorktree>,
    /// Local branches, then remote-tracking branches (`origin/main`), the names a base can be chosen from.
    pub branches: Vec<String>,
    /// True when more branches or worktrees existed than were returned.
    pub truncated: bool,
    /// The branch work is usually compared with: where the remote's HEAD points if it is known, otherwise `main` or
    /// `master` if one exists; absent when nothing says.
    pub default_base: Option<String>,
    pub notices: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewFile {
    /// Relative to the root of the repository, with forward slashes.
    pub path: String,
    /// Git's one-letter status: A, M, D or T (a type change). A rename is a D and an A.
    pub status: String,
    /// Lines added and removed; absent for a binary file.
    pub added: Option<u64>,
    pub removed: Option<u64>,
    pub binary: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewChanges {
    /// The base as the owner chose it, and the full ref it was resolved to.
    pub base: String,
    pub base_ref: String,
    /// The commit the branch left the base at, and the commit the worktree is on.
    pub merge_base: String,
    pub head: String,
    /// The branch checked out in the worktree; absent when detached.
    pub branch: Option<String>,
    /// Commits on the worktree's HEAD that the base lacks, and commits on the base that HEAD lacks.
    pub ahead: u64,
    pub behind: u64,
    /// At most `MAX_FILES`, in path order.
    pub files: Vec<ReviewFile>,
    pub truncated: bool,
    pub total: usize,
    /// Files changed in the worktree but not committed (tracked changes and untracked files): not part of this review.
    /// Absent when that could not be read, which a notice then says.
    pub uncommitted: Option<usize>,
    pub notices: Vec<String>,
}

fn git_ok(dir: &Path, args: &[&str], limit: usize, repo: &Path) -> Result<Vec<u8>, GitError> {
    let out = run(dir, args, limit)?;
    if out.code != Some(0) {
        return Err(failure(&out, repo));
    }
    if out.capped {
        return Err(GitError::TooLarge);
    }
    Ok(out.stdout)
}

fn text_of(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).trim().to_string()
}

/// Parses `git worktree list --porcelain -z`: one block per worktree, fields ending in NUL, a block ending in an
/// empty field.
fn parse_worktrees(raw: &[u8]) -> Vec<GitWorktree> {
    let text = String::from_utf8_lossy(raw);
    let mut list: Vec<GitWorktree> = Vec::new();
    let mut current: Option<GitWorktree> = None;
    for field in text.split('\0') {
        if field.is_empty() {
            if let Some(done) = current.take() {
                list.push(done);
            }
            continue;
        }
        if let Some(path) = field.strip_prefix("worktree ") {
            if let Some(done) = current.take() {
                list.push(done);
            }
            current = Some(GitWorktree {
                path: path.to_string(),
                head: None,
                branch: None,
                detached: false,
                bare: false,
                main: list.is_empty(),
                locked: false,
                prunable: false,
            });
            continue;
        }
        let Some(w) = current.as_mut() else { continue };
        if let Some(oid) = field.strip_prefix("HEAD ") {
            w.head = Some(oid.to_string());
        } else if let Some(branch) = field.strip_prefix("branch ") {
            w.branch = Some(branch.strip_prefix("refs/heads/").unwrap_or(branch).to_string());
        } else if field == "detached" {
            w.detached = true;
        } else if field == "bare" {
            w.bare = true;
        } else if field == "locked" || field.starts_with("locked ") {
            w.locked = true;
        } else if field == "prunable" || field.starts_with("prunable ") {
            w.prunable = true;
        }
    }
    if let Some(done) = current.take() {
        list.push(done);
    }
    list
}

/// The branches a base can be chosen from: every local branch, then every remote-tracking branch other than a
/// remote's `HEAD` pointer. The second value is true when the list was cut.
fn branch_names(root: &Path, repo: &Path) -> Result<(Vec<String>, bool), GitError> {
    let raw = git_ok(root, &["for-each-ref", "--format=%(refname)", "refs/heads", "refs/remotes"], 8 * 1024 * 1024, repo)?;
    let mut local = Vec::new();
    let mut remote = Vec::new();
    for line in String::from_utf8_lossy(&raw).lines() {
        if let Some(name) = line.strip_prefix("refs/heads/") {
            local.push(name.to_string());
        } else if let Some(name) = line.strip_prefix("refs/remotes/") {
            if !name.ends_with("/HEAD") {
                remote.push(name.to_string());
            }
        }
    }
    local.sort();
    remote.sort();
    let mut all = local;
    all.extend(remote);
    let truncated = all.len() > MAX_BRANCHES;
    all.truncate(MAX_BRANCHES);
    Ok((all, truncated))
}

fn default_base(root: &Path, branches: &[String]) -> Option<String> {
    let has = |name: &str| branches.iter().any(|b| b == name);
    if let Ok(out) = run(root, &["symbolic-ref", "--short", "refs/remotes/origin/HEAD"], 4 * 1024) {
        if out.code == Some(0) {
            let remote = text_of(&out.stdout);
            let local = remote.strip_prefix("origin/").unwrap_or(&remote).to_string();
            if has(&local) {
                return Some(local);
            }
            if has(&remote) {
                return Some(remote);
            }
        }
    }
    ["main", "master"].iter().find(|n| has(n)).map(|n| (*n).to_string())
}

/// The worktrees of the repository containing `repo`, the branches a base can be chosen from, and the likely base.
pub fn worktrees(repo: &Path) -> Result<GitWorktrees, GitError> {
    check_dir(repo)?;
    let root = toplevel(repo)?;
    let raw = git_ok(&root, &["worktree", "list", "--porcelain", "-z"], 8 * 1024 * 1024, repo)?;
    let mut list = parse_worktrees(&raw);
    let mut truncated = list.len() > MAX_WORKTREES;
    list.truncate(MAX_WORKTREES);
    let (branches, cut) = branch_names(&root, repo)?;
    truncated |= cut;
    let default_base = default_base(&root, &branches);
    Ok(GitWorktrees { worktrees: list, branches, truncated, default_base, notices: Vec::new() })
}

/// A base the owner chose, resolved to a full ref. Only a branch of this repository is a base: a name that is not
/// one (an option, a revision expression, a path) is refused before git sees it.
fn resolve_base(root: &Path, repo: &Path, base: &str) -> Result<String, GitError> {
    if base.is_empty() || base.starts_with('-') || base.contains('\0') {
        return Err(GitError::PathRefused("the base is not a branch name".into()));
    }
    let (branches, _) = branch_names(root, repo)?;
    // `branch_names` lists local branches first, so a local branch wins over a remote-tracking one of the same name.
    if !branches.iter().any(|b| b == base) {
        return Err(GitError::Failed(format!("{base} is not a branch of this repository")));
    }
    let local = format!("refs/heads/{base}");
    let known_local = git_ok(root, &["for-each-ref", "--format=%(refname)", &local], 64 * 1024, repo)?;
    if text_of(&known_local) == local {
        Ok(local)
    } else {
        Ok(format!("refs/remotes/{base}"))
    }
}

/// The commit the worktree is on.
fn head_of(root: &Path) -> Result<String, GitError> {
    let out = run(root, &["rev-parse", "--verify", "--quiet", "HEAD^{commit}"], 4 * 1024)?;
    if out.code != Some(0) {
        return Err(GitError::Failed("this worktree has no commit yet, so there is nothing to compare".into()));
    }
    Ok(text_of(&out.stdout))
}

fn merge_base(root: &Path, repo: &Path, base_ref: &str) -> Result<String, GitError> {
    let out = run(root, &["merge-base", base_ref, "HEAD"], 4 * 1024)?;
    match out.code {
        Some(0) => Ok(text_of(&out.stdout)),
        Some(1) => Err(GitError::Failed("this branch and the base share no history, so there is nothing to compare".into())),
        _ => Err(failure(&out, repo)),
    }
}

fn parse_name_status(raw: &[u8]) -> Vec<(String, String)> {
    let text = String::from_utf8_lossy(raw);
    let mut fields = text.split('\0').filter(|f| !f.is_empty());
    let mut files = Vec::new();
    while let Some(status) = fields.next() {
        let Some(path) = fields.next() else { break };
        files.push((status.chars().next().map(|c| c.to_string()).unwrap_or_default(), path.to_string()));
    }
    files
}

/// `git diff --numstat -z` (no renames): `added TAB removed TAB path NUL`, with `-` for both when the file is binary.
fn parse_numstat(raw: &[u8]) -> std::collections::HashMap<String, (Option<u64>, Option<u64>)> {
    let text = String::from_utf8_lossy(raw);
    let mut counts = std::collections::HashMap::new();
    for record in text.split('\0').filter(|r| !r.is_empty()) {
        let mut parts = record.splitn(3, '\t');
        let (Some(added), Some(removed), Some(path)) = (parts.next(), parts.next(), parts.next()) else { continue };
        counts.insert(path.to_string(), (added.parse().ok(), removed.parse().ok()));
    }
    counts
}

const DIFF_FLAGS: [&str; 5] = ["--no-color", "--no-ext-diff", "--no-textconv", "--no-renames", "--ignore-submodules=none"];

/// What the branch checked out in the worktree containing `repo` changed against `base`: the files, with the kind
/// of change and the lines added and removed, and how many uncommitted files this leaves out.
pub fn review_changes(repo: &Path, base: &str) -> Result<ReviewChanges, GitError> {
    check_dir(repo)?;
    let root = toplevel(repo)?;
    let base_ref = resolve_base(&root, repo, base)?;
    let head = head_of(&root)?;
    let merge_base = merge_base(&root, repo, &base_ref)?;

    let mut names = vec!["diff", "--name-status", "-z"];
    names.extend(DIFF_FLAGS);
    names.extend([merge_base.as_str(), head.as_str(), "--"]);
    let listed = parse_name_status(&git_ok(&root, &names, 32 * 1024 * 1024, repo)?);

    let mut numbers = vec!["diff", "--numstat", "-z"];
    numbers.extend(DIFF_FLAGS);
    numbers.extend([merge_base.as_str(), head.as_str(), "--"]);
    let counts = parse_numstat(&git_ok(&root, &numbers, 32 * 1024 * 1024, repo)?);

    let total = listed.len();
    let files: Vec<ReviewFile> = listed
        .into_iter()
        .take(MAX_FILES)
        .map(|(status, path)| {
            let (added, removed) = counts.get(&path).copied().unwrap_or((None, None));
            let binary = added.is_none() && removed.is_none();
            ReviewFile { path, status, added, removed, binary }
        })
        .collect();

    let range = format!("{base_ref}...HEAD");
    let counted = git_ok(&root, &["rev-list", "--left-right", "--count", &range], 4 * 1024, repo)?;
    let counted = text_of(&counted);
    let mut sides = counted.split_whitespace().map(|n| n.parse::<u64>().unwrap_or(0));
    let (behind, ahead) = (sides.next().unwrap_or(0), sides.next().unwrap_or(0));

    let mut notices = Vec::new();
    let (uncommitted, branch) = match status(&root) {
        Ok(s) => (Some(s.total), s.branch.head),
        Err(e) => {
            notices.push(format!("Could not check this worktree for uncommitted changes: {e}"));
            (None, None)
        }
    };
    if let Some(n) = uncommitted.filter(|n| *n > 0) {
        let (files, are) = if n == 1 { ("file", "is") } else { ("files", "are") };
        notices.push(format!("{n} changed {files} in this worktree {are} not committed and not part of this review."));
    }
    Ok(ReviewChanges {
        base: base.to_string(),
        base_ref,
        merge_base,
        head,
        branch,
        ahead,
        behind,
        truncated: files.len() < total,
        files,
        total,
        uncommitted,
        notices,
    })
}

/// The unified diff of one file the branch changed against `base`. `head` is the commit the list was made at: if the
/// worktree has moved since, this refuses, so a diff is never for a different commit than the list that led to it.
pub fn review_diff(repo: &Path, base: &str, head: &str, path: &str) -> Result<GitDiff, GitError> {
    check_path(path)?;
    check_dir(repo)?;
    let root = toplevel(repo)?;
    let base_ref = resolve_base(&root, repo, base)?;
    let now = head_of(&root)?;
    if now != head {
        return Err(GitError::Failed("this worktree has moved on since the list was read: refresh to see its changes".into()));
    }
    let merge_base = merge_base(&root, repo, &base_ref)?;
    let mut args = vec!["diff"];
    args.extend(DIFF_FLAGS);
    args.extend([merge_base.as_str(), head, "--", path]);
    let out = run(&root, &args, MAX_DIFF_BYTES)?;
    if !out.capped && out.code != Some(0) {
        return Err(failure(&out, repo));
    }
    let (text, cut) = cut_text(&out.stdout, MAX_DIFF_BYTES);
    let binary = !out.capped && is_binary(&text);
    Ok(GitDiff { text, truncated: out.capped || cut, binary, notices: Vec::new() })
}

// ---- the commands the webview calls ------------------------------------------------------------------

#[tauri::command]
pub async fn git_worktrees(repo: String) -> Result<GitWorktrees, String> {
    tauri::async_runtime::spawn_blocking(move || worktrees(Path::new(&repo)).map_err(|e| e.to_string()))
        .await
        .map_err(|e| format!("listing the worktrees did not finish: {e}"))?
}

#[tauri::command]
pub async fn git_review_changes(repo: String, base: String) -> Result<ReviewChanges, String> {
    tauri::async_runtime::spawn_blocking(move || review_changes(Path::new(&repo), &base).map_err(|e| e.to_string()))
        .await
        .map_err(|e| format!("reading the branch's changes did not finish: {e}"))?
}

#[tauri::command]
pub async fn git_review_diff(repo: String, base: String, head: String, path: String) -> Result<GitDiff, String> {
    tauri::async_runtime::spawn_blocking(move || review_diff(Path::new(&repo), &base, &head, &path).map_err(|e| e.to_string()))
        .await
        .map_err(|e| format!("reading the diff did not finish: {e}"))?
}
