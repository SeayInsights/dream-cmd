//! Reviewing what a worktree's branch changed against a base, before anything merges (spec FR-011, ADR 0004).
//!
//! The three reads here are the git panel's (`super`): the same hardened way of starting git (no hook, no
//! fsmonitor, no external diff, no textconv, literal pathspecs, an output cap and a time limit), and the same shapes
//! where they fit. They differ in what is compared. The panel shows the working tree against the index; this
//! compares two commits, the merge-base of the base and the worktree's HEAD against that HEAD, so it shows what the
//! branch added and not what the base has moved on to since. Comparing two commits runs no filter, so there is
//! nothing to override or trust. A submodule is shown as the two commits it was moved between (`--submodule=short`):
//! with `diff.submodule=diff`, in the repository's configuration or the owner's own, git would otherwise look inside
//! it, under the configuration of the submodule, which can name a program.
//!
//! What this does not show is said, not hidden: files changed but not committed in the worktree are counted and not
//! listed, a rename is two lines (a deletion and an addition), as in the panel's diffs, and a file whose name is not
//! valid text is listed approximately and cannot be opened.
//!
//! Every read of one review is made at one commit, the worktree's HEAD when the list is read (`review_changes_at`),
//! so a commit made while the reads run cannot make the summary disagree with the list.
//!
//! Git older than 2.36 does not know `worktree list -z`; the list is then read without it (a worktree path that
//! contains a newline would be misread, which the response says). Git older than 2.15 is not supported: every read
//! starts git with `--no-optional-locks`, which 2.15 introduced, and says what git said when it does not know it.

use std::collections::HashMap;
use std::path::Path;

use serde::Serialize;

use super::{
    check_dir, check_path, cut_text, failure, first_line, git_dirs, is_binary, run, status, toplevel, GitDiff, GitError, MAX_DIFF_BYTES,
    MAX_FILES,
};

/// The most branches returned in the base list; the response says when there were more. A base outside the list can
/// still be used: it is checked against the repository, not against this list.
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
    /// Local branches, then remote-tracking branches (`origin/main`) that no local branch shares a name with: the
    /// names a base is usually chosen from.
    pub branches: Vec<String>,
    /// True when more branches or worktrees existed than were returned.
    pub truncated: bool,
    /// The branch work is usually compared with: where a remote's HEAD points if one is known (`origin`'s first),
    /// otherwise `main` or `master` if one exists; absent when nothing says.
    pub default_base: Option<String>,
    pub notices: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewFile {
    /// Relative to the root of the repository, with forward slashes. Approximate when `text_name` is false.
    pub path: String,
    /// Git's one-letter status: A, M, D or T (a type change). A rename is a D and an A.
    pub status: String,
    /// Lines added and removed; absent for a binary file and for a file whose name is not valid text.
    pub added: Option<u64>,
    pub removed: Option<u64>,
    pub binary: bool,
    /// False when the file's name is not valid text: `path` is then an approximation (and may equal another file's),
    /// its counts are not known, and its diff cannot be asked for.
    pub text_name: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewChanges {
    /// The base as the owner chose it, and the full ref it was resolved to.
    pub base: String,
    pub base_ref: String,
    /// The commit the branch left the base at, and the commit the worktree was on when this was read.
    pub merge_base: String,
    pub head: String,
    /// The branch checked out in the worktree; absent when detached.
    pub branch: Option<String>,
    /// Commits on `head` that the base lacks, and commits on the base that `head` lacks.
    pub ahead: u64,
    pub behind: u64,
    /// At most `MAX_FILES`, in path order.
    pub files: Vec<ReviewFile>,
    pub truncated: bool,
    pub total: usize,
    /// Files changed in the worktree but not committed: not part of this review. Absent when that could not be
    /// read, which a notice then says.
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

/// Parses `git worktree list --porcelain`: one block per worktree. With `-z` the fields end in NUL and a block in an
/// empty field; without it they end in a newline and a block in a blank line.
pub fn parse_worktrees(raw: &[u8], separator: u8) -> Vec<GitWorktree> {
    let text = String::from_utf8_lossy(raw);
    let mut list: Vec<GitWorktree> = Vec::new();
    let mut current: Option<GitWorktree> = None;
    for field in text.split(separator as char) {
        let field = if separator == b'\n' { field.strip_suffix('\r').unwrap_or(field) } else { field };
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

/// The branches a base can be chosen from: every local branch, then every remote-tracking branch that is not a
/// remote's `HEAD` pointer and that no local branch shares a name with (a local branch named `origin/main` wins, as
/// it does when it is used as a base, so the name is listed once). The second value is true when the list was cut, and
/// the third is a notice for each problem git reported while listing (a ref it called broken, a ref with a broken name),
/// whatever its wording, because a base that is missing from the list for that reason should be said to be.
fn branch_names(root: &Path, repo: &Path, max: usize) -> Result<(Vec<String>, bool, Vec<String>), GitError> {
    let out = run(root, &["for-each-ref", "--format=%(refname)", "refs/heads", "refs/remotes"], 8 * 1024 * 1024)?;
    if out.code != Some(0) {
        return Err(failure(&out, repo));
    }
    if out.capped {
        return Err(GitError::TooLarge);
    }
    let left_out: Vec<String> = out
        .stderr
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| format!("Git reported a problem while listing the branches: {}", line.trim_start_matches("warning: ")))
        .collect();
    let mut local = Vec::new();
    let mut remote = Vec::new();
    for line in String::from_utf8_lossy(&out.stdout).lines() {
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
    remote.retain(|name| local.binary_search(name).is_err());
    let mut all = local;
    all.extend(remote);
    let truncated = all.len() > max;
    all.truncate(max);
    Ok((all, truncated, left_out))
}

/// What `git show-ref --verify --quiet <ref>` meant: exit 0 the ref exists, exit 1 it does not (a name that is not a
/// valid ref too); anything else is git failing, which is an error and never the answer "no such branch".
pub fn classify_show_ref(code: Option<i32>, stderr: &str) -> Result<bool, GitError> {
    match code {
        Some(0) => Ok(true),
        Some(1) => Ok(false),
        other => {
            let why = first_line(stderr);
            Err(GitError::Failed(if why.is_empty() { format!("exit code {other:?}") } else { why }))
        }
    }
}

/// Whether the repository has exactly this full ref. `show-ref --verify` takes a full ref name and nothing else, so
/// what is asked about is never read as an option or a revision expression.
fn ref_exists(root: &Path, full: &str) -> Result<bool, GitError> {
    let out = run(root, &["show-ref", "--verify", "--quiet", full], 4 * 1024)?;
    classify_show_ref(out.code, &out.stderr)
}

/// Where a remote's HEAD points, as a base name: the local branch of that name if there is one, else the
/// remote-tracking one (`upstream/trunk`). `origin` is preferred; otherwise the first remote that has one.
fn remote_head_base(root: &Path) -> Result<Option<String>, GitError> {
    let out = run(root, &["for-each-ref", "--format=%(refname)%09%(symref)", "refs/remotes"], 1024 * 1024)?;
    if out.code != Some(0) {
        return Err(failure(&out, root));
    }
    let mut targets: Vec<(String, String)> = Vec::new();
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        let Some((name, target)) = line.split_once('\t') else { continue };
        let (Some(remote), Some(target)) = (name.strip_prefix("refs/remotes/").and_then(|n| n.strip_suffix("/HEAD")), target.strip_prefix("refs/remotes/")) else {
            continue;
        };
        targets.push((remote.to_string(), target.to_string()));
    }
    targets.sort_by_key(|(remote, _)| (remote != "origin", remote.clone()));
    let Some((remote, target)) = targets.into_iter().next() else { return Ok(None) };
    let local = target.strip_prefix(&format!("{remote}/")).unwrap_or(&target).to_string();
    if ref_exists(root, &format!("refs/heads/{local}"))? {
        Ok(Some(local))
    } else if ref_exists(root, &format!("refs/remotes/{target}"))? {
        Ok(Some(target))
    } else {
        Ok(None)
    }
}

fn default_base(root: &Path) -> Result<Option<String>, GitError> {
    if let Some(base) = remote_head_base(root)? {
        return Ok(Some(base));
    }
    for name in ["main", "master"] {
        if ref_exists(root, &format!("refs/heads/{name}"))? {
            return Ok(Some(name.to_string()));
        }
    }
    Ok(None)
}

/// The worktrees of the repository containing `repo`, the branches a base can be chosen from, and the likely base.
pub fn worktrees(repo: &Path) -> Result<GitWorktrees, GitError> {
    worktrees_limited(repo, Some("-z"), MAX_WORKTREES, MAX_BRANCHES)
}

/// Whether git's complaint says it does not know a switch it was given (what git before 2.36 says to `-z`, and what
/// any git says to a switch it has never had).
pub fn is_unknown_switch(stderr: &str) -> bool {
    stderr.contains("unknown switch") || stderr.contains("unknown option") || stderr.contains("usage:")
}

/// `worktrees` with the switch that asks for NUL separators (`-z`, which git 2.36 added; `None` reads the line form
/// at once) and the two cuts as parameters. When git does not know the switch the list is read in the line form with
/// a notice, so a test can reach that fallback with a switch no git knows, and the cuts without hundreds of worktrees.
pub fn worktrees_limited(repo: &Path, nul_switch: Option<&str>, max_worktrees: usize, max_branches: usize) -> Result<GitWorktrees, GitError> {
    check_dir(repo)?;
    let root = toplevel(repo)?;
    let mut notices = Vec::new();
    let mut separator = if nul_switch.is_some() { b'\0' } else { b'\n' };
    let mut args = vec!["worktree", "list", "--porcelain"];
    if let Some(switch) = nul_switch {
        args.push(switch);
    }
    let mut out = run(&root, &args, 8 * 1024 * 1024)?;
    if nul_switch.is_some() && out.code != Some(0) && is_unknown_switch(&out.stderr) {
        out = run(&root, &["worktree", "list", "--porcelain"], 8 * 1024 * 1024)?;
        separator = b'\n';
    }
    if out.code != Some(0) {
        return Err(failure(&out, repo));
    }
    if out.capped {
        return Err(GitError::TooLarge);
    }
    if separator == b'\n' {
        notices.push("This git does not list worktrees with NUL separators (it is older than 2.36): a worktree whose path contains a newline would be listed wrongly.".to_string());
    }
    let mut list = parse_worktrees(&out.stdout, separator);
    let mut truncated = list.len() > max_worktrees;
    list.truncate(max_worktrees);
    let (branches, cut, left_out) = branch_names(&root, repo, max_branches)?;
    truncated |= cut;
    notices.extend(left_out);
    let default_base = default_base(&root)?;
    Ok(GitWorktrees { worktrees: list, branches, truncated, default_base, notices })
}

/// A base the owner chose, resolved to a full ref. Only a branch of this repository is a base, whether or not it is in
/// the (cut) list the panel shows: it must be exactly `refs/heads/<base>` or `refs/remotes/<base>`. A name that is not
/// one (an option, a revision expression, a path, a tag) is refused before git is asked anything about it.
fn resolve_base(root: &Path, base: &str) -> Result<String, GitError> {
    if base.is_empty() || base.starts_with('-') || base.contains('\0') || base.contains('\n') {
        return Err(GitError::PathRefused("the base is not a branch name".into()));
    }
    // a local branch wins over a remote-tracking one of the same name
    for prefix in ["refs/heads/", "refs/remotes/"] {
        let full = format!("{prefix}{base}");
        if ref_exists(root, &full)? {
            return Ok(full);
        }
    }
    Err(GitError::Said(format!("{base} is not a branch of this repository")))
}

/// Whether a name read from a HEAD file is a plain ref name that can be asked about: `refs/...` with nothing in it that
/// git would read as a pattern or a revision expression.
pub fn is_plain_ref(name: &str) -> bool {
    name.starts_with("refs/")
        && !name.ends_with('/')
        && !name.contains("//")
        && !name.contains("..")
        && !name.contains("@{")
        && !name.chars().any(|c| c.is_control() || " *?[\\^~:".contains(c))
}

/// Why `HEAD^{commit}` could not be read, given what git said about the branch HEAD names: `branch_ref` is that branch
/// (none when HEAD is detached), `listed` is what `for-each-ref` printed for it, and `stderr` is what it complained of.
/// `on_disk` is whether a ref file for that branch exists, which git does not list when it cannot use it (a symbolic
/// ref that leads to a broken one, say). "No commit yet" is said only for a plain ref name that lists nothing, that git
/// did not complain of at all, and that has no ref file. A complaint of any kind (a ref git calls broken, say), a name
/// that is not a plain ref, a ref that lists but does not lead to a commit, or a ref file git cannot use is something
/// wrong with the repository and is said to be.
pub fn why_no_head(branch_ref: Option<&str>, listed: &str, stderr: &str, on_disk: bool) -> GitError {
    if let Some(complaint) = stderr.lines().map(str::trim).find(|l| !l.is_empty()) {
        return GitError::Failed(complaint.trim_start_matches("warning: ").to_string());
    }
    match branch_ref {
        None => GitError::Failed("this worktree's HEAD names a commit that git cannot read".into()),
        Some(name) if !is_plain_ref(name) => GitError::Failed(format!("this worktree's HEAD names {name:?}, which is not a branch")),
        Some(name) if listed.lines().any(|l| l.trim() == name) => GitError::Failed(format!("{name} does not lead to a commit that git can read")),
        Some(name) if on_disk => GitError::Failed(format!("{name} exists but git cannot use it")),
        Some(_) => GitError::Said("this worktree has no commit yet, so there is nothing to compare".into()),
    }
}

/// The commit the worktree is on.
fn head_of(root: &Path) -> Result<String, GitError> {
    let out = run(root, &["rev-parse", "--verify", "--quiet", "HEAD^{commit}"], 4 * 1024)?;
    match out.code {
        Some(0) => return Ok(text_of(&out.stdout)),
        // exit 1 is "no such revision", which an unborn branch and a broken ref both give: ask what HEAD names
        Some(1) => {}
        _ => return Err(failure(&out, root)),
    }
    // git will not say what HEAD names once that branch's ref is broken ("No such ref: HEAD"), so the HEAD file git keeps
    // for this worktree is read: `ref: refs/heads/<branch>`, or a commit id when HEAD is detached
    let dirs = git_dirs(root)?;
    let head_file = std::fs::read_to_string(dirs.git_dir.join("HEAD")).unwrap_or_default();
    let branch_ref = head_file.trim().strip_prefix("ref:").map(|name| name.trim().to_string()).filter(|name| !name.is_empty());
    // only a plain ref name is passed on: what a HEAD file says is not trusted to be a ref, or even an argument
    let (listed, complaint, on_disk) = match branch_ref.as_deref().filter(|name| is_plain_ref(name)) {
        Some(name) => {
            let out = run(root, &["for-each-ref", "--format=%(refname)", name], 64 * 1024)?;
            if out.code != Some(0) {
                return Err(failure(&out, root));
            }
            // git lists nothing for a ref it cannot use, so whether a ref file is there is asked of the disk: where git
            // keeps it is asked of git
            let placed = run(root, &["rev-parse", "--git-path", name], 4 * 1024)?;
            if placed.code != Some(0) {
                return Err(failure(&placed, root));
            }
            let path = std::path::PathBuf::from(text_of(&placed.stdout));
            let path = if path.is_absolute() { path } else { root.join(path) };
            (String::from_utf8_lossy(&out.stdout).into_owned(), out.stderr, std::fs::symlink_metadata(path).is_ok())
        }
        None => (String::new(), String::new(), false),
    };
    Err(why_no_head(branch_ref.as_deref(), &listed, &complaint, on_disk))
}

/// A commit id as git prints it: 40 hex digits, or 64 for a repository using SHA-256.
fn is_oid(text: &str) -> bool {
    (text.len() == 40 || text.len() == 64) && text.bytes().all(|b| b.is_ascii_hexdigit())
}

/// What `git rev-parse --is-shallow-repository` printed: `true` or `false`. Anything else (a git that does not know the
/// option prints it back, or fails) is an error, never an answer.
pub fn classify_shallow(code: Option<i32>, stdout: &str, stderr: &str) -> Result<bool, GitError> {
    match (code, stdout.trim()) {
        (Some(0), "true") => Ok(true),
        (Some(0), "false") => Ok(false),
        (Some(0), printed) => Err(GitError::Failed(format!("git does not say whether this repository is shallow: it printed {printed:?}"))),
        (other, _) => {
            let why = first_line(stderr);
            Err(GitError::Failed(if why.is_empty() { format!("exit code {other:?}") } else { why }))
        }
    }
}

fn is_shallow(root: &Path) -> Result<bool, GitError> {
    let out = run(root, &["rev-parse", "--is-shallow-repository"], 1024)?;
    classify_shallow(out.code, &String::from_utf8_lossy(&out.stdout), &out.stderr)
}

fn merge_base(root: &Path, repo: &Path, base_ref: &str, head: &str) -> Result<String, GitError> {
    let out = run(root, &["merge-base", base_ref, head], 4 * 1024)?;
    match out.code {
        Some(0) => Ok(text_of(&out.stdout)),
        Some(1) if is_shallow(root)? => Err(GitError::Said(
            "no history shared with the base was found, and this repository is a shallow clone: the history that would show one may not have been fetched".into(),
        )),
        Some(1) => Err(GitError::Said("this branch and the base share no history, so there is nothing to compare".into())),
        _ => Err(failure(&out, repo)),
    }
}

/// Parses `git diff --name-status -z`: pairs of a status and a path, as the bytes git printed (a path need not be
/// valid text).
pub fn parse_name_status(raw: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut fields = raw.split(|b| *b == 0).filter(|f| !f.is_empty());
    let mut files = Vec::new();
    while let Some(status) = fields.next() {
        let Some(path) = fields.next() else { break };
        files.push((String::from_utf8_lossy(status).chars().next().map(|c| c.to_string()).unwrap_or_default(), path.to_vec()));
    }
    files
}

/// Parses `git diff --numstat -z` (no renames): `added TAB removed TAB path NUL`, with `-` for both when the file is
/// binary. The path is everything after the second tab, so a path that contains a tab is read whole.
pub fn parse_numstat(raw: &[u8]) -> HashMap<Vec<u8>, (Option<u64>, Option<u64>)> {
    let mut counts = HashMap::new();
    for record in raw.split(|b| *b == 0).filter(|r| !r.is_empty()) {
        let mut parts = record.splitn(3, |b| *b == b'\t');
        let (Some(added), Some(removed), Some(path)) = (parts.next(), parts.next(), parts.next()) else { continue };
        let number = |field: &[u8]| std::str::from_utf8(field).ok().and_then(|s| s.parse::<u64>().ok());
        counts.insert(path.to_vec(), (number(added), number(removed)));
    }
    counts
}

/// Parses `git rev-list --left-right --count a...b`: the commits only on the left, then those only on the right.
pub fn parse_counts(printed: &str) -> Option<(u64, u64)> {
    let mut parts = printed.split_whitespace();
    let (left, right) = (parts.next()?.parse().ok()?, parts.next()?.parse().ok()?);
    parts.next().is_none().then_some((left, right))
}

/// The notice that goes with a list that has a name which is not valid text.
pub const NOT_TEXT_NOTICE: &str = "Some file names are not valid text: they are listed approximately, without line counts, and cannot be opened.";

/// The rows for the changed files: at most `limit` of them, and the notice to give when any name was not valid text. A
/// name that is not valid text is shown approximately, with no counts (the approximation could equal another file's),
/// and cannot be opened.
pub fn assemble_files(
    listed: Vec<(String, Vec<u8>)>,
    counts: &HashMap<Vec<u8>, (Option<u64>, Option<u64>)>,
    limit: usize,
) -> (Vec<ReviewFile>, Option<String>) {
    let any_not_text = listed.iter().any(|(_, raw)| std::str::from_utf8(raw).is_err());
    let files = listed
        .into_iter()
        .take(limit)
        .map(|(status, raw)| match String::from_utf8(raw) {
            Ok(path) => {
                let (added, removed) = counts.get(path.as_bytes()).copied().unwrap_or((None, None));
                let binary = added.is_none() && removed.is_none();
                ReviewFile { path, status, added, removed, binary, text_name: true }
            }
            Err(bad) => ReviewFile {
                path: String::from_utf8_lossy(bad.as_bytes()).into_owned(),
                status,
                added: None,
                removed: None,
                binary: false,
                text_name: false,
            },
        })
        .collect();
    (files, any_not_text.then(|| NOT_TEXT_NOTICE.to_string()))
}

const DIFF_FLAGS: [&str; 5] = ["--no-color", "--no-ext-diff", "--no-textconv", "--no-renames", "--submodule=short"];

/// What the branch checked out in the worktree containing `repo` changed against `base`: the files, with the kind
/// of change and the lines added and removed, and how many uncommitted files this leaves out.
pub fn review_changes(repo: &Path, base: &str) -> Result<ReviewChanges, GitError> {
    check_dir(repo)?;
    let root = toplevel(repo)?;
    let head = head_of(&root)?;
    review_changes_at(repo, base, &head)
}

/// `review_changes` for the commit `head`, which every read below then uses, never the worktree's HEAD of the moment:
/// a commit made while the reads run cannot make the summary disagree with the list.
pub fn review_changes_at(repo: &Path, base: &str, head: &str) -> Result<ReviewChanges, GitError> {
    check_dir(repo)?;
    if !is_oid(head) {
        return Err(GitError::Said("the commit to review is not a commit id".into()));
    }
    let root = toplevel(repo)?;
    let base_ref = resolve_base(&root, base)?;
    let merge_base = merge_base(&root, repo, &base_ref, head)?;

    let mut names = vec!["diff", "--name-status", "-z"];
    names.extend(DIFF_FLAGS);
    names.extend([merge_base.as_str(), head, "--"]);
    let name_status = git_ok(&root, &names, 32 * 1024 * 1024, repo)?;
    let listed = parse_name_status(&name_status);

    let mut numbers = vec!["diff", "--numstat", "-z"];
    numbers.extend(DIFF_FLAGS);
    numbers.extend([merge_base.as_str(), head, "--"]);
    let counts = parse_numstat(&git_ok(&root, &numbers, 32 * 1024 * 1024, repo)?);

    let total = listed.len();
    let (files, not_text_notice) = assemble_files(listed, &counts, MAX_FILES);

    let range = format!("{base_ref}...{head}");
    let counted = text_of(&git_ok(&root, &["rev-list", "--left-right", "--count", &range], 4 * 1024, repo)?);
    let (behind, ahead) = parse_counts(&counted)
        .ok_or_else(|| GitError::Failed(format!("could not read how far the branch is from the base: git printed {counted:?}")))?;

    let mut notices: Vec<String> = not_text_notice.into_iter().collect();
    let (uncommitted, branch) = match status(&root) {
        Ok(s) => (Some(s.total), s.branch.head),
        Err(e) => {
            notices.push(format!("Could not check this worktree for uncommitted changes: {e}"));
            (None, None)
        }
    };
    if let Some(n) = uncommitted.filter(|n| *n > 0) {
        let (noun, are) = if n == 1 { ("file", "is") } else { ("files", "are") };
        notices.push(format!("{n} changed {noun} in this worktree {are} not committed and not part of this review."));
    }
    Ok(ReviewChanges {
        base: base.to_string(),
        base_ref,
        merge_base,
        head: head.to_string(),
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
    let base_ref = resolve_base(&root, base)?;
    let now = head_of(&root)?;
    if now != head {
        return Err(GitError::Said("this worktree has moved on since the list was read: refresh to see its changes".into()));
    }
    let merge_base = merge_base(&root, repo, &base_ref, head)?;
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
