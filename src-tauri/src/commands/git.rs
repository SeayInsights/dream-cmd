//! Git status and diff for a repository the webview names, through the git command line.
//!
//! Nothing heavy goes to the webview: the file list is cut at `MAX_FILES` and says how many there were in
//! all, and a diff is cut at `MAX_DIFF_BYTES` and says so. Everything shown is what git printed; a field git
//! did not give (no upstream, no commit yet, a detached head) is absent, not filled in.
//!
//! Git is run so that reading a repository runs nothing it names, and changes it as little as git allows (`status`
//! does not write; `git diff` can refresh a stale index once, see below):
//! - `--no-optional-locks` stops `git status` from refreshing, and so rewriting, the index (a panel that
//!   refreshes when files change must not cause file changes of its own);
//! - `core.fsmonitor` is turned off, and diffs run with `--no-ext-diff` and `--no-textconv`, because a
//!   repository's own configuration can name a program for each;
//! - a run that passes its time limit, or whose output passes its cap, ends git and every program git started
//!   (`ProcessTree`): a trusted repository's filters are programs git starts, and ending git alone would leave a
//!   hung one running, one more for every refresh;
//! - `core.hooksPath` points at the null device, so no hook runs: `git diff` can refresh the index and write it
//!   back even under `--no-optional-locks`, and that write runs the repository's `post-index-change` hook, a
//!   program the repository names. (The write itself happens at most once for stale file times, and `status`
//!   does not write at all.);
//! - `--literal-pathspecs` and a `--` before every path make a path a file name, never an option or a
//!   pattern;
//! - a filter a repository's configuration defines (`filter.<name>.clean` or `.process`, which git runs when it
//!   compares a file with the index) is overridden with an empty command for that run. Git only runs a filter
//!   the configuration names, so each name is read first (`git config --get-regexp`, which runs nothing) and
//!   overridden, along with `required`, so an overridden filter can neither run nor make the command fail.
//!   The cost is real and is reported, not hidden: a file that a content-changing filter governs (git-lfs,
//!   keyword expansion) is compared as it is on disk, so it can be listed as modified when git itself would
//!   call it unchanged. Both responses carry a notice that names the filters that were not run;
//! - status and diff run with `--ignore-submodules=dirty`, because looking inside a submodule starts git there
//!   with the submodule's own configuration, which this module cannot read in advance. A notice says so when
//!   the index records any nested repository (a submodule, or a repository added with `git add`); to see inside
//!   one, open it itself.
//!
//! The one thing the owner can turn back on is the filters, per repository (`trust_filters`): a repository the owner
//! has chosen to trust has its filters run as git runs them, which is what makes a git-lfs or keyword-expansion file
//! show as git itself shows it. Every other protection above stays on for a trusted repository.
//!
//! What this does not cover: git's own "dubious ownership" check is the guard for a repository another user
//! owns, and it is shown as an error; a setting this list does not name (a new kind of program git learns to
//! run from configuration) would need adding here. Variables such as `GIT_DIR` in the app's own environment
//! are not cleared; the webview cannot set them.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::process_tree::ProcessTree;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

/// The most changed files returned; the response says how many there were in all.
pub const MAX_FILES: usize = 5000;
/// The most diff text returned, in bytes.
pub const MAX_DIFF_BYTES: usize = 1024 * 1024;
/// The most `git status` output read; a change list larger than this is refused, not guessed at.
const MAX_STATUS_BYTES: usize = 32 * 1024 * 1024;
/// How long one git command may run.
const GIT_TIMEOUT: Duration = Duration::from_secs(20);
/// How long git is given to finish by itself once its output reached the limit, before it is ended.
const CAP_GRACE: Duration = Duration::from_millis(150);
/// How long the end of git's output is waited for once git itself has exited.
const READER_WAIT: Duration = Duration::from_secs(5);
const MAX_STDERR_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GitError {
    NotADirectory(String),
    NotARepository(String),
    GitMissing,
    /// Git ran and failed; the text is what it said, without its "fatal:" prefix.
    Failed(String),
    Timeout(u64),
    TooLarge,
    /// The path is not one this command will pass to git (it leaves the repository or is not a file here).
    PathRefused(String),
    /// An answer in words that is not a failure of git (a base that is not a branch, a worktree that has moved on):
    /// it is shown as it is, with no "git failed" in front of it.
    Said(String),
}

impl std::fmt::Display for GitError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            GitError::NotADirectory(p) => write!(f, "not a directory: {p}"),
            GitError::NotARepository(p) => write!(f, "not a git repository: {p}"),
            GitError::GitMissing => write!(f, "git is not installed or is not on the PATH"),
            GitError::Failed(why) => write!(f, "git failed: {why}"),
            GitError::Timeout(secs) => write!(f, "git did not finish within {secs} seconds"),
            GitError::TooLarge => write!(f, "the list of changes is too large to read"),
            GitError::PathRefused(why) => write!(f, "that path is not allowed: {why}"),
            GitError::Said(words) => write!(f, "{words}"),
        }
    }
}

impl std::error::Error for GitError {}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitBranch {
    /// The branch name; absent when the head is detached.
    pub head: Option<String>,
    pub detached: bool,
    /// The commit id; absent in a repository with no commit yet.
    pub oid: Option<String>,
    pub upstream: Option<String>,
    /// Commits here that the upstream lacks; absent when there is no upstream to compare with.
    pub ahead: Option<u32>,
    pub behind: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum FileKind {
    Ordinary,
    Renamed,
    Copied,
    Unmerged,
    Untracked,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitFile {
    /// Relative to the root of the repository, with forward slashes.
    pub path: String,
    /// The old name, for a rename or a copy.
    pub orig_path: Option<String>,
    /// Git's one-letter status of the staged side (M, A, D, R, C, T, U); absent when unchanged there.
    pub index: Option<String>,
    /// The same for the working tree side.
    pub worktree: Option<String>,
    pub kind: FileKind,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitStatus {
    pub branch: GitBranch,
    /// At most `MAX_FILES`, in git's order.
    pub files: Vec<GitFile>,
    /// True when `files` is shorter than what git reported.
    pub truncated: bool,
    /// How many files git reported in all.
    pub total: usize,
    /// Things the reader of this list needs to know about how it was made, in plain words: a repository's
    /// filters that were not run, submodules that were not looked into.
    pub notices: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DiffArea {
    Staged,
    Unstaged,
    Untracked,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitDiff {
    /// A unified diff, as git printed it, cut at `MAX_DIFF_BYTES`.
    pub text: String,
    pub truncated: bool,
    /// Git reported the file as binary and printed no lines.
    pub binary: bool,
    /// As on `GitStatus`: how this diff was made, where that changes what it shows.
    pub notices: Vec<String>,
}

struct Output {
    stdout: Vec<u8>,
    /// More output was available than the limit; the reader stopped and git was ended.
    capped: bool,
    stderr: String,
    code: Option<i32>,
}

fn base_command(dir: &Path, overrides: &[String]) -> Command {
    let mut command = Command::new("git");
    command
        .current_dir(dir)
        .args(["--no-optional-locks", "--literal-pathspecs", "-c", "core.fsmonitor=false", "-c", "core.quotepath=off"])
        // Reading never needs a hook, and `git diff` can refresh the index even with the flag above, which runs the
        // repository's `post-index-change` hook: a program the repository names. The null device holds no hooks.
        .args(["-c", "core.hooksPath=/dev/null"]);
    for setting in overrides {
        command.args(["-c", setting]);
    }
    command
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_OPTIONAL_LOCKS", "0")
        // No git the app starts may use the network. A partial clone lacks objects that git fetches over a transport, with
        // the repository's own `core.sshCommand` or remote helper, when a read needs one: that writes into the repository
        // and starts a program the repository names. `GIT_ALLOW_PROTOCOL` is an allow-list of transports and "none" allows
        // no protocol at all, whatever the repository's configuration says (a `protocol.<name>.allow` setting is
        // overridden by it, a `-c protocol.allow=never` is not, and `GIT_NO_LAZY_FETCH` is honoured only by some gits).
        // Reading a repository needs no transport.
        .env("GIT_ALLOW_PROTOCOL", "none")
        .env("LC_ALL", "C")
        .env("LANGUAGE", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW: no console window flashes up
    }
    command
}

/// Reads `source` to its end, keeping at most `limit` bytes. The flag says the output was longer than that. A read
/// that fails partway is an error: it is not the end of the output, and a caller must not take what was read so
/// far for all of it.
fn read_capped(mut source: impl Read, limit: usize) -> std::io::Result<(Vec<u8>, bool)> {
    let mut data = Vec::new();
    let mut chunk = [0u8; 64 * 1024];
    loop {
        match source.read(&mut chunk) {
            Ok(0) => return Ok((data, false)),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
            Ok(n) => {
                data.extend_from_slice(&chunk[..n]);
                if data.len() > limit {
                    data.truncate(limit);
                    return Ok((data, true));
                }
            }
        }
    }
}

/// Runs git in `dir` with the standard hardening and no filter overrides: for the commands that run no filter
/// (`rev-parse`, `config`, `ls-files`).
fn run(dir: &Path, args: &[&str], stdout_limit: usize) -> Result<Output, GitError> {
    run_with(dir, &[], args, stdout_limit)
}

fn run_with(dir: &Path, overrides: &[String], args: &[&str], stdout_limit: usize) -> Result<Output, GitError> {
    let mut command = base_command(dir, overrides);
    command.args(args);
    execute(command, stdout_limit, READER_WAIT, GIT_TIMEOUT)
}

/// Starts `command` (stdin closed, stdout and stderr piped), reads its output with a cap, and ends it if it runs
/// too long. An output that could not be read to its end, or never ends, is an error, never a result that looks
/// complete.
fn execute(mut command: Command, stdout_limit: usize, reader_wait: Duration, timeout: Duration) -> Result<Output, GitError> {
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    ProcessTree::prepare(&mut command);
    let mut child = command.spawn().map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound => GitError::GitMissing,
        _ => GitError::Failed(e.to_string()),
    })?;
    // Git can start programs of its own (the filters of a repository the owner trusts), and ending git alone would
    // leave them running: every way this function ends git ends them too.
    let tree = ProcessTree::adopt(&child);
    let stdout = child.stdout.take().expect("stdout is piped");
    let stderr = child.stderr.take().expect("stderr is piped");

    let capped = Arc::new(AtomicBool::new(false));
    let (out_tx, out_rx) = mpsc::channel();
    let flag = Arc::clone(&capped);
    std::thread::spawn(move || {
        let result = read_capped(stdout, stdout_limit);
        if matches!(result, Ok((_, true))) {
            flag.store(true, Ordering::SeqCst);
        }
        let _ = out_tx.send(result);
    });
    let (err_tx, err_rx) = mpsc::channel();
    std::thread::spawn(move || {
        // What git says on stderr is only used to explain a failure, so a read error here is not fatal.
        let data = read_capped(stderr, MAX_STDERR_BYTES).map(|(data, _)| data).unwrap_or_default();
        let _ = err_tx.send(data);
    });

    let deadline = Instant::now() + timeout;
    let code = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.code(),
            Ok(None) => {}
            Err(e) => {
                // Without knowing whether git is still running it is ended, so it is not left behind.
                tree.kill();
                let _ = child.kill();
                let _ = child.wait();
                return Err(GitError::Failed(e.to_string()));
            }
        }
        if capped.load(Ordering::SeqCst) {
            // The reader stopped at the limit. Git may have written its last bytes and be about to exit (it then
            // reports success, and the caller sees both that and `capped`); one that is still writing is blocked
            // on a pipe nobody reads, and is ended after a short wait.
            let grace = Instant::now() + CAP_GRACE;
            break loop {
                match child.try_wait() {
                    Ok(Some(status)) => break status.code(),
                    Ok(None) if Instant::now() < grace => std::thread::sleep(Duration::from_millis(2)),
                    _ => {
                        tree.kill();
                        let _ = child.kill();
                        let _ = child.wait();
                        break None;
                    }
                }
            };
        }
        if Instant::now() > deadline {
            tree.kill();
            let _ = child.kill();
            let _ = child.wait();
            return Err(GitError::Timeout(timeout.as_secs()));
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    // git has exited, so its output should end at once; if something it started still holds the pipe it does not,
    // and waiting for it would hold a worker thread for as long as that helper lives.
    let (stdout, hit) = match out_rx.recv_timeout(reader_wait) {
        Ok(Ok(read)) => read,
        Ok(Err(e)) => return Err(GitError::Failed(format!("reading git's output failed: {e}"))),
        Err(mpsc::RecvTimeoutError::Timeout) => {
            return Err(GitError::Failed("git finished but its output did not end: a program it started is still holding it open".into()))
        }
        Err(mpsc::RecvTimeoutError::Disconnected) => return Err(GitError::Failed("reading git's output stopped unexpectedly".into())),
    };
    let stderr = String::from_utf8_lossy(&err_rx.recv_timeout(reader_wait).unwrap_or_default()).into_owned();
    Ok(Output { stdout, capped: hit, stderr, code })
}
fn first_line(text: &str) -> String {
    let line = text.lines().find(|l| !l.trim().is_empty()).unwrap_or("").trim();
    line.strip_prefix("fatal: ").unwrap_or(line).to_string()
}

fn failure(out: &Output, repo: &Path) -> GitError {
    if out.stderr.contains("not a git repository") {
        GitError::NotARepository(repo.display().to_string())
    } else {
        let why = first_line(&out.stderr);
        GitError::Failed(if why.is_empty() { format!("exit code {:?}", out.code) } else { why })
    }
}

fn check_dir(repo: &Path) -> Result<(), GitError> {
    if repo.is_dir() {
        Ok(())
    } else {
        Err(GitError::NotADirectory(repo.display().to_string()))
    }
}

/// What is said for a bare repository, which keeps its history and no working files: `git status` has nothing to read there.
/// The panel matches the start of this sentence to show the worktree list in place of a failure.
pub const BARE_REPOSITORY: &str = "This folder is a bare repository: it has no working files of its own. Its worktrees are where the work is.";

fn is_bare(repo: &Path) -> bool {
    matches!(run(repo, &["rev-parse", "--is-bare-repository"], 1024), Ok(out) if out.code == Some(0) && String::from_utf8_lossy(&out.stdout).trim() == "true")
}

/// Where the commands that only read refs and worktrees run: the working tree's root, or for a bare repository its own directory.
pub fn root_or_bare(repo: &Path) -> Result<PathBuf, GitError> {
    match toplevel(repo) {
        Err(GitError::Said(said)) if said == BARE_REPOSITORY => {
            let out = run(repo, &["rev-parse", "--absolute-git-dir"], 64 * 1024)?;
            if out.code != Some(0) {
                return Err(failure(&out, repo));
            }
            Ok(PathBuf::from(String::from_utf8_lossy(&out.stdout).trim()))
        }
        other => other,
    }
}

/// The root of the working tree that contains `repo`. Paths git prints are relative to it, so every
/// command runs from there whatever directory inside the repository was named.
pub fn toplevel(repo: &Path) -> Result<PathBuf, GitError> {
    check_dir(repo)?;
    let out = run(repo, &["rev-parse", "--show-toplevel"], 64 * 1024)?;
    if out.code != Some(0) {
        if is_bare(repo) {
            return Err(GitError::Said(BARE_REPOSITORY.to_string()));
        }
        return Err(failure(&out, repo));
    }
    if out.capped {
        return Err(GitError::Failed("the repository's path is too long to read".into()));
    }
    let root = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if root.is_empty() {
        return Err(GitError::Failed("this directory has no working tree".into()));
    }
    Ok(PathBuf::from(root))
}

/// Where git keeps this working tree's own files (its index and HEAD) and the files it shares with other
/// working trees of the same repository (refs, packed-refs). They are one directory, inside the working tree
/// as `.git`, in an ordinary repository; in a linked worktree or a submodule `.git` is only a file and they
/// are elsewhere.
pub struct GitDirs {
    pub git_dir: PathBuf,
    pub common_dir: PathBuf,
}

pub fn git_dirs(root: &Path) -> Result<GitDirs, GitError> {
    git_dirs_using(root, "--path-format=absolute")
}

/// `git_dirs` with the option that asks for absolute paths as a parameter, so a test can stand in for a git that
/// does not understand it.
fn git_dirs_using(root: &Path, path_format: &str) -> Result<GitDirs, GitError> {
    let absolute = |args: &[&str]| -> Result<Option<PathBuf>, GitError> {
        let out = run(root, args, 64 * 1024)?;
        if out.code != Some(0) {
            return Ok(None);
        }
        if out.capped {
            return Err(GitError::Failed("a path git reported is too long to read".into()));
        }
        // A git that does not know an option may print it back on standard output and still exit successfully, so
        // what came out is a path only if it is exactly one line holding an absolute path.
        Ok(single_absolute_path(&String::from_utf8_lossy(&out.stdout)))
    };
    let git_dir = absolute(&["rev-parse", "--absolute-git-dir"])?
        .ok_or_else(|| GitError::Failed("could not find the repository's git directory".into()))?;
    // `--path-format` needs git 2.31; without it the common directory is taken to be the git directory, which is
    // true everywhere except a linked worktree.
    let common_dir = absolute(&["rev-parse", path_format, "--git-common-dir"])?.unwrap_or_else(|| git_dir.clone());
    Ok(GitDirs { git_dir, common_dir })
}

/// Whether the index records any nested repository (mode 160000). The list is cut at 64 MiB, which is more than a
/// million entries. If git has already finished when the cut is made, the list is taken to contain one, because
/// saying so costs a notice and not saying so costs the truth; if git was still writing it is ended, and the
/// exit-code check above refuses the repository instead.
fn has_gitlinks(root: &Path) -> Result<bool, GitError> {
    has_gitlinks_limited(root, 64 * 1024 * 1024)
}

/// `has_gitlinks` with the size at which the scan is cut as a parameter, so a test can reach the cut with a small one.
fn has_gitlinks_limited(root: &Path, max_bytes: usize) -> Result<bool, GitError> {
    let out = run(root, &["ls-files", "--stage", "-z"], max_bytes)?;
    if out.code != Some(0) {
        return Err(failure(&out, root));
    }
    if out.capped {
        return Ok(true);
    }
    Ok(out.stdout.split(|b| *b == 0).any(|record| record.starts_with(b"160000 ")))
}

/// What `git rev-parse` printed, if it is exactly one line holding an absolute path.
fn single_absolute_path(printed: &str) -> Option<PathBuf> {
    let mut lines = printed.lines();
    let first = lines.next()?.trim();
    if first.is_empty() || lines.any(|rest| !rest.trim().is_empty()) {
        return None;
    }
    let path = PathBuf::from(first);
    path.is_absolute().then_some(path)
}

/// A repository opened for a command: its working tree root and the filter overrides to run git with.
struct Opened {
    root: PathBuf,
    /// The names of the filters the repository's configuration defines.
    filters: Vec<String>,
    overrides: Vec<String>,
    notices: Vec<String>,
}

/// The settings that stop git running a filter program the repository's configuration names: the filter's
/// `clean` and `process` commands are emptied and `required` is turned off. Names come from the configuration
/// itself, read with a command that runs nothing; one that cannot be passed safely refuses the repository
/// instead of leaving that filter active.
fn filter_overrides(root: &Path) -> Result<(Vec<String>, Vec<String>), GitError> {
    let out = run(root, &["config", "--get-regexp", "-z", r"^filter\..*\.(clean|process)$"], 1024 * 1024)?;
    // exit code 1 means no such setting, which is the normal case
    if out.code != Some(0) && out.code != Some(1) {
        return Err(failure(&out, root));
    }
    // A list cut short would leave the filters after the cut active, so the repository is not opened.
    if out.capped {
        return Err(GitError::Failed(
            "the repository's configuration is too large to read safely, so the repository was not opened".into(),
        ));
    }
    let mut names: Vec<String> = Vec::new();
    for record in String::from_utf8_lossy(&out.stdout).split('\0') {
        let key = record.split('\n').next().unwrap_or("");
        let Some(inner) = key.strip_prefix("filter.").and_then(|rest| rest.rsplit_once('.')).map(|(name, _)| name) else {
            continue;
        };
        if inner.contains('=') || inner.contains('\n') {
            return Err(GitError::Failed(
                "a filter in this repository's configuration has a name that cannot be overridden, so the repository was not opened".into(),
            ));
        }
        if !names.iter().any(|n| n == inner) {
            names.push(inner.to_string());
        }
    }
    let overrides = names
        .iter()
        .flat_map(|name| [format!("filter.{name}.clean="), format!("filter.{name}.process="), format!("filter.{name}.required=false")])
        .collect();
    Ok((names, overrides))
}

/// Opens the repository for a command. A repository the owner has chosen to trust (`trust_filters`) has nothing
/// overridden, so git runs the filters its configuration names; every other protection stays. Nothing is read from
/// its configuration to be overridden either, so a filter whose name could not be overridden does not refuse it.
fn open(repo: &Path, trust_filters: bool) -> Result<Opened, GitError> {
    let root = toplevel(repo)?;
    let (filters, overrides) = if trust_filters { (Vec::new(), Vec::new()) } else { filter_overrides(&root)? };
    // Looking inside a submodule, or any nested repository recorded in the index (a gitlink, which exists with or
    // without a .gitmodules entry), runs git there with its own configuration; so the panel does not.
    let mut notices = Vec::new();
    if has_gitlinks(&root)? {
        notices.push(
            "Changes inside submodules and nested repositories are not checked: only whether the recorded commit changed is shown.".to_string(),
        );
    }
    Ok(Opened { root, filters, overrides, notices })
}

/// The notice for filters that were not run, naming only those that govern one of `paths`: a filter nothing
/// here uses (git-lfs set up globally, say) changes nothing about what is shown, so it is not mentioned. Which
/// filter governs a path is read from the attributes (`git check-attr`), which runs nothing.
fn filter_notice(opened: &Opened, paths: &[&str]) -> Result<Option<String>, GitError> {
    if opened.filters.is_empty() || paths.is_empty() {
        return Ok(None);
    }
    let mut used: Vec<String> = Vec::new();
    for chunk in paths.chunks(100) {
        let mut args = vec!["check-attr", "-z", "filter", "--"];
        args.extend(chunk.iter().copied());
        let out = run(&opened.root, &args, 4 * 1024 * 1024)?;
        if out.code != Some(0) {
            return Err(failure(&out, &opened.root));
        }
        if out.capped {
            return Err(GitError::Failed("too many paths to check which filters govern them".into()));
        }
        // the output is NUL-separated triples: path, attribute, value
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        let fields: Vec<&str> = text.split('\0').collect();
        for triple in fields.chunks(3) {
            if let [_, _, value] = triple {
                if opened.filters.iter().any(|f| f == value) && !used.iter().any(|u| u == value) {
                    used.push((*value).to_string());
                }
            }
        }
    }
    if used.is_empty() {
        return Ok(None);
    }
    let listed = used.iter().map(|n| format!("\"{n}\"")).collect::<Vec<_>>().join(", ");
    let (kind, them, govern) = if used.len() == 1 { ("filter", "it", "governs") } else { ("filters", "they", "govern") };
    Ok(Some(format!(
        "Not run, for safety: this repository's {kind} {listed}. Files {them} {govern} may be listed as modified when git itself would call them unchanged. To run {them}, trust this repository (the switch above)."
    )))
}

fn parse_branch_header(line: &str, branch: &mut GitBranch) {
    if let Some(oid) = line.strip_prefix("# branch.oid ") {
        branch.oid = (oid != "(initial)").then(|| oid.to_string());
    } else if let Some(head) = line.strip_prefix("# branch.head ") {
        if head == "(detached)" {
            branch.detached = true;
        } else {
            branch.head = Some(head.to_string());
        }
    } else if let Some(upstream) = line.strip_prefix("# branch.upstream ") {
        branch.upstream = Some(upstream.to_string());
    } else if let Some(counts) = line.strip_prefix("# branch.ab ") {
        let mut parts = counts.split(' ');
        branch.ahead = parts.next().and_then(|a| a.strip_prefix('+')).and_then(|a| a.parse().ok());
        branch.behind = parts.next().and_then(|b| b.strip_prefix('-')).and_then(|b| b.parse().ok());
    }
}

fn letter(c: char) -> Option<String> {
    (c != '.').then(|| c.to_string())
}

/// Parses `git status --porcelain=v2 --branch -z`: records end in NUL, and a rename or copy is followed by
/// one more record holding the old name. The second value is how many records of a kind that lists a file could
/// not be read and were left out, so that the caller can say the list is incomplete.
fn parse_status(raw: &[u8]) -> (GitStatus, usize) {
    let text = String::from_utf8_lossy(raw);
    let mut records = text.split('\0').peekable();
    let mut branch = GitBranch { head: None, detached: false, oid: None, upstream: None, ahead: None, behind: None };
    let mut files = Vec::new();
    let mut total = 0usize;
    let mut skipped = 0usize;
    while let Some(record) = records.next() {
        if record.is_empty() {
            continue;
        }
        if record.starts_with("# ") {
            parse_branch_header(record, &mut branch);
            continue;
        }
        let file = match record.as_bytes()[0] {
            b'1' => {
                let parts: Vec<&str> = record.splitn(9, ' ').collect();
                if parts.len() < 9 {
                    skipped += 1;
                    continue;
                }
                let mut xy = parts[1].chars();
                let (x, y) = (xy.next().unwrap_or('.'), xy.next().unwrap_or('.'));
                GitFile { path: parts[8].to_string(), orig_path: None, index: letter(x), worktree: letter(y), kind: FileKind::Ordinary }
            }
            b'2' => {
                let parts: Vec<&str> = record.splitn(10, ' ').collect();
                if parts.len() < 10 {
                    skipped += 1;
                    continue;
                }
                let mut xy = parts[1].chars();
                let (x, y) = (xy.next().unwrap_or('.'), xy.next().unwrap_or('.'));
                let kind = if parts[8].starts_with('C') { FileKind::Copied } else { FileKind::Renamed };
                let orig = records.next().map(str::to_string);
                GitFile { path: parts[9].to_string(), orig_path: orig, index: letter(x), worktree: letter(y), kind }
            }
            b'u' => {
                let parts: Vec<&str> = record.splitn(11, ' ').collect();
                if parts.len() < 11 {
                    skipped += 1;
                    continue;
                }
                let mut xy = parts[1].chars();
                let (x, y) = (xy.next().unwrap_or('.'), xy.next().unwrap_or('.'));
                GitFile { path: parts[10].to_string(), orig_path: None, index: letter(x), worktree: letter(y), kind: FileKind::Unmerged }
            }
            b'?' => match record.strip_prefix("? ") {
                Some(path) => GitFile { path: path.to_string(), orig_path: None, index: None, worktree: None, kind: FileKind::Untracked },
                None => {
                    skipped += 1;
                    continue;
                }
            },
            // an ignored file: not asked for, and not a change
            b'!' => continue,
            _ => {
                skipped += 1;
                continue;
            }
        };
        total += 1;
        if files.len() < MAX_FILES {
            // Git prints forward slashes on every platform; a backslash in a name is part of the name.
            files.push(file);
        }
    }
    (GitStatus { branch, truncated: files.len() < total, files, total, notices: Vec::new() }, skipped)
}

/// Puts the notices on a parsed status, in one place: the filter notice, what the repository opening found (nested
/// repositories), records that could not be read, and file names that are not valid text.
fn assemble_status(parsed: (GitStatus, usize), filter_notice: Option<String>, opened_notices: &[String], names_not_text: bool) -> GitStatus {
    let (mut status, skipped) = parsed;
    status.notices = filter_notice.into_iter().chain(opened_notices.iter().cloned()).collect();
    status.notices.extend(unreadable_notice(skipped));
    if names_not_text {
        status.notices.push("Some file names are not valid text: they are listed approximately and cannot be opened.".to_string());
    }
    status
}

/// The notice for records git printed that could not be read, so a list that is missing files says so.
fn unreadable_notice(skipped: usize) -> Option<String> {
    match skipped {
        0 => None,
        1 => Some("1 entry git reported could not be read and is not listed.".to_string()),
        n => Some(format!("{n} entries git reported could not be read and are not listed.")),
    }
}

/// The changed, staged, unmerged and untracked files of the repository containing `repo`, with its branch.
pub fn status(repo: &Path) -> Result<GitStatus, GitError> {
    status_trusting(repo, false)
}

/// `status`, for a repository the owner may have chosen to trust: when `trust_filters` is true its filters are run,
/// as git itself would run them, and nothing else about how git is started changes.
pub fn status_trusting(repo: &Path, trust_filters: bool) -> Result<GitStatus, GitError> {
    status_with(repo, trust_filters, MAX_STATUS_BYTES)
}

/// `status` with the size above which the change list is refused as a parameter, so a test can reach the refusal
/// with a small one.
fn status_with(repo: &Path, trust_filters: bool, max_bytes: usize) -> Result<GitStatus, GitError> {
    let opened = open(repo, trust_filters)?;
    let args = ["status", "--porcelain=v2", "--branch", "-z", "--untracked-files=all", "--ignore-submodules=dirty"];
    let out = run_with(&opened.root, &opened.overrides, &args, max_bytes)?;
    if out.capped {
        return Err(GitError::TooLarge);
    }
    if out.code != Some(0) {
        return Err(failure(&out, repo));
    }
    let parsed = parse_status(&out.stdout);
    let paths: Vec<&str> = parsed.0.files.iter().map(|f| f.path.as_str()).collect();
    let filter_notice = filter_notice(&opened, &paths)?;
    // A name git printed that is not valid UTF-8 was turned into text with replacement characters, so it is not
    // exactly the file's name and cannot be used to ask for it.
    let names_not_text = std::str::from_utf8(&out.stdout).is_err();
    Ok(assemble_status(parsed, filter_notice, &opened.notices, names_not_text))
}

/// A path the diff commands will hand to git: relative, inside the repository, a file name.
fn check_path(path: &str) -> Result<(), GitError> {
    let refuse = |why: &str| Err(GitError::PathRefused(why.to_string()));
    if path.is_empty() {
        return refuse("it is empty");
    }
    if path.contains('\0') {
        return refuse("it contains a NUL character");
    }
    // A backslash separates directories only on Windows; elsewhere it is an ordinary character in a name. A drive
    // prefix ("C:") is refused everywhere: it is not a path inside a repository on any platform git runs on.
    let backslash_separates = cfg!(windows);
    let bytes = path.as_bytes();
    if path.starts_with('/') || (backslash_separates && path.starts_with('\\')) || (bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':') {
        return refuse("it is not relative to the repository");
    }
    if path.split(|c| c == '/' || (backslash_separates && c == '\\')).any(|part| part == "..") {
        return refuse("it leaves the repository");
    }
    Ok(())
}

fn cut_text(bytes: &[u8], limit: usize) -> (String, bool) {
    let mut text = String::from_utf8_lossy(bytes).into_owned();
    let mut cut = false;
    if text.len() > limit {
        let mut end = limit;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
        cut = true;
    }
    (text, cut)
}

fn is_binary(text: &str) -> bool {
    text.lines().any(|l| l.starts_with("Binary files ") && l.ends_with(" differ"))
}

/// The unified diff of one file: `Staged` is index against the last commit, `Unstaged` is the working tree
/// against the index, and `Untracked` shows a file git does not track as a new file. An untracked path is
/// checked against git's own list of untracked files first, so this cannot be used to read a file that is
/// outside the repository, ignored, or tracked.
pub fn diff(repo: &Path, path: &str, area: DiffArea) -> Result<GitDiff, GitError> {
    diff_trusting(repo, path, area, false)
}

/// `diff`, for a repository the owner may have chosen to trust (see `status_trusting`).
pub fn diff_trusting(repo: &Path, path: &str, area: DiffArea, trust_filters: bool) -> Result<GitDiff, GitError> {
    check_path(path)?;
    let opened = open(repo, trust_filters)?;
    let (root, overrides) = (&opened.root, &opened.overrides);
    // `--submodule=short`: with `diff.submodule=diff` set, git would otherwise run a diff inside the submodule, and read
    // the configuration the submodule itself names (an external diff, a textconv), which this does not trust
    let common = ["--no-color", "--no-ext-diff", "--no-textconv", "--no-renames", "--submodule=short"];
    let out = match area {
        DiffArea::Staged => {
            let mut args = vec!["diff", "--cached", "--ignore-submodules=dirty"];
            args.extend(common);
            args.extend(["--", path]);
            run_with(root, overrides, &args, MAX_DIFF_BYTES)?
        }
        DiffArea::Unstaged => {
            let mut args = vec!["diff", "--ignore-submodules=dirty"];
            args.extend(common);
            args.extend(["--", path]);
            run_with(root, overrides, &args, MAX_DIFF_BYTES)?
        }
        DiffArea::Untracked => {
            let listed = run(root, &["ls-files", "--others", "--exclude-standard", "-z", "--", path], 64 * 1024)?;
            if listed.code != Some(0) {
                return Err(failure(&listed, repo));
            }
            let mut expected = path.as_bytes().to_vec();
            expected.push(0);
            if listed.stdout != expected {
                return Err(GitError::PathRefused("it is not an untracked file of this repository".into()));
            }
            let null = if cfg!(windows) { "NUL" } else { "/dev/null" };
            let mut args = vec!["diff", "--no-index"];
            args.extend(common);
            args.extend(["--", null, path]);
            run_with(root, overrides, &args, MAX_DIFF_BYTES)?
        }
    };
    // `git diff --no-index` exits with 1 when the files differ, which is the normal case there.
    let acceptable = if area == DiffArea::Untracked { matches!(out.code, Some(0) | Some(1)) } else { out.code == Some(0) };
    if !out.capped && !acceptable {
        return Err(failure(&out, repo));
    }
    let (text, cut) = cut_text(&out.stdout, MAX_DIFF_BYTES);
    let binary = !out.capped && is_binary(&text);
    let notices = filter_notice(&opened, &[path])?.into_iter().chain(opened.notices.iter().cloned()).collect();
    Ok(GitDiff { text, truncated: out.capped || cut, binary, notices })
}

// ---- the commands the webview calls ------------------------------------------------------------------
//
// They are `async` so that a slow git runs on a worker thread; a synchronous command would run on the main
// thread and freeze the window while git works.

#[tauri::command]
pub async fn git_status(repo: String, trust_filters: bool) -> Result<GitStatus, String> {
    tauri::async_runtime::spawn_blocking(move || status_trusting(Path::new(&repo), trust_filters).map_err(|e| e.to_string()))
        .await
        .map_err(|e| format!("git status did not finish: {e}"))?
}

#[tauri::command]
pub async fn git_diff(repo: String, path: String, area: DiffArea, trust_filters: bool) -> Result<GitDiff, String> {
    tauri::async_runtime::spawn_blocking(move || diff_trusting(Path::new(&repo), &path, area, trust_filters).map_err(|e| e.to_string()))
        .await
        .map_err(|e| format!("git diff did not finish: {e}"))?
}

mod review;
pub use review::*;
mod write;
pub use write::*;

#[cfg(test)]
mod tests;
