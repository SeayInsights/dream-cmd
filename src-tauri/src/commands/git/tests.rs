// Unit tests of the private reading and running code in git.rs. They start small programs of their own (a shell, to
// stand in for git), which is why they live in a file of their own: the checks that git.rs starts nothing but git
// can then read the whole of git.rs, with no need to tell test code from production code.
use super::*;
use std::io::{Error, ErrorKind};

/// `status` for an untrusted repository, with the size above which the change list is refused as a parameter, so a
/// test can reach the refusal with a small one.
fn status_limited(repo: &Path, max_bytes: usize) -> Result<GitStatus, GitError> {
    status_with(repo, false, max_bytes)
}

/// Yields `first`, then fails with `error`.
struct FailsAfter {
    first: Vec<u8>,
    error: Option<Error>,
}

impl Read for FailsAfter {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if !self.first.is_empty() {
            let n = self.first.len().min(buf.len());
            buf[..n].copy_from_slice(&self.first[..n]);
            self.first.drain(..n);
            return Ok(n);
        }
        match self.error.take() {
            Some(e) => Err(e),
            None => Ok(0),
        }
    }
}

// A read that fails halfway is not the end of the output. Treating it as one would hand a partial list to a
// caller that takes it for the whole list (no filters named, no changes, no gitlinks).
#[test]
fn a_read_error_is_an_error_and_not_the_end_of_the_output() {
    let source = FailsAfter { first: b"partial".to_vec(), error: Some(Error::other("the pipe broke")) };
    let result = read_capped(source, 1024);
    assert!(result.is_err(), "a failed read was taken for the end of the output: {result:?}");
}

/// Plays back a script of reads: bytes, or an error of the given kind.
struct Script(std::collections::VecDeque<Result<Vec<u8>, ErrorKind>>);

impl Read for Script {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        match self.0.pop_front() {
            Some(Ok(bytes)) => {
                buf[..bytes.len()].copy_from_slice(&bytes);
                Ok(bytes.len())
            }
            Some(Err(kind)) => Err(Error::new(kind, "scripted")),
            None => Ok(0),
        }
    }
}

// A read that was only interrupted by a signal has not ended the output: what follows it is part of it. The
// test puts data after the interruption, so a reader that stopped there would return "ab" and fail.
#[test]
fn an_interrupted_read_is_tried_again_and_the_output_after_it_is_kept() {
    let source = Script([Ok(b"ab".to_vec()), Err(ErrorKind::Interrupted), Ok(b"cd".to_vec())].into());
    assert_eq!(read_capped(source, 1024).unwrap(), (b"abcd".to_vec(), false));
}

#[test]
fn a_clean_end_is_the_end() {
    let source = Script([Ok(b"whole".to_vec())].into());
    assert_eq!(read_capped(source, 1024).unwrap(), (b"whole".to_vec(), false));
}

#[test]
fn output_over_the_limit_is_cut_and_says_so() {
    let source = FailsAfter { first: vec![b'x'; 100], error: None };
    let (data, cut) = read_capped(source, 10).unwrap();
    assert_eq!((data.len(), cut), (10, true));
}

fn piped(mut command: Command) -> Command {
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    command
}

// git can exit while something it started still holds the output pipe open. Waiting for the end of the
// output then never finishes; the command has to fail instead of hanging a worker thread for good.
#[cfg(unix)]
#[test]
fn a_helper_that_keeps_the_pipe_open_after_git_exits_fails_the_command_instead_of_hanging() {
    let mut command = Command::new("sh");
    command.args(["-c", "sleep 20 & echo hello"]);
    let started = Instant::now();
    let result = execute(piped(command), 1024, Duration::from_millis(300), Duration::from_secs(20));
    assert!(started.elapsed() < Duration::from_secs(10), "it waited {:?}", started.elapsed());
    assert!(matches!(result, Err(GitError::Failed(_))), "{:?}", result.map(|o| o.stdout));
}

#[test]
fn a_program_that_finishes_normally_reports_its_output_and_code() {
    let mut command = if cfg!(windows) { Command::new("cmd") } else { Command::new("sh") };
    if cfg!(windows) {
        command.args(["/c", "echo hello"]);
    } else {
        command.args(["-c", "echo hello"]);
    }
    let out = execute(piped(command), 1024, Duration::from_secs(5), Duration::from_secs(20)).unwrap();
    assert_eq!(out.code, Some(0));
    assert!(String::from_utf8_lossy(&out.stdout).contains("hello"));
    assert!(!out.capped);
}

// ---- the limits the commands enforce, reached with small ones ------------------------------------------------

fn temp_repo(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("git-unit-{}-{tag}", std::process::id()));
    force_remove(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    git_here(&dir, &["init", "-q", "-b", "main"]);
    git_here(&dir, &["config", "commit.gpgsign", "false"]);
    git_here(&dir, &["config", "core.autocrlf", "false"]);
    std::fs::write(dir.join("a.txt"), "one\n").unwrap();
    git_here(&dir, &["add", "-A"]);
    git_here(&dir, &["-c", "user.name=T", "-c", "user.email=t@e.com", "commit", "-q", "-m", "first"]);
    dir
}

fn git_here(dir: &Path, args: &[&str]) {
    let out = std::process::Command::new("git").current_dir(dir).args(args).output().expect("git must be installed to run these tests");
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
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

// A git that runs too long is ended and reported, not waited for. The limit is a parameter so the test can use a
// short one; production passes GIT_TIMEOUT.
#[test]
fn a_command_that_runs_past_its_time_limit_is_ended_and_reported() {
    let mut command = if cfg!(windows) { Command::new("ping") } else { Command::new("sleep") };
    if cfg!(windows) {
        command.args(["-n", "30", "127.0.0.1"]);
    } else {
        command.arg("30");
    }
    let started = Instant::now();
    let result = execute(piped(command), 1024, Duration::from_secs(5), Duration::from_millis(400));
    assert!(started.elapsed() < Duration::from_secs(10), "it waited {:?}", started.elapsed());
    assert!(matches!(result, Err(GitError::Timeout(_))), "{:?}", result.map(|o| o.stdout));
}

// A change list larger than the limit is refused, not cut and shown as if it were whole.
#[test]
fn a_status_larger_than_the_limit_is_refused_instead_of_cut() {
    let dir = temp_repo("toolarge");
    for i in 0..20 {
        std::fs::write(dir.join(format!("new-file-number-{i:02}.txt")), "x").unwrap();
    }
    assert!(status(&dir).is_ok(), "the control: the same repository is fine with the real limit");
    let result = status_limited(&dir, 100);
    force_remove(&dir);
    assert_eq!(result.map(|s| s.total), Err(GitError::TooLarge));
}

// `--path-format=absolute` needs git 2.31. Without it the common directory is taken to be the git directory, which
// is true everywhere except a linked worktree; the lookup must still answer, not fail.
#[test]
fn the_git_directories_are_found_even_when_the_path_format_option_is_not_understood() {
    let main = temp_repo("dirs-main");
    let linked = std::env::temp_dir().join(format!("git-unit-{}-dirs-linked", std::process::id()));
    force_remove(&linked);
    git_here(&main, &["worktree", "add", "-q", "-b", "topic", &linked.to_string_lossy().replace('\\', "/")]);

    let real = git_dirs(&linked).unwrap();
    assert_ne!(real.git_dir, real.common_dir, "in a linked worktree the shared directory is not the worktree's own");

    // Two ways a git can fail to understand the option. One that knows `--path-format` and rejects the value exits
    // with an error. One that does not know it at all (before 2.31) prints the unknown option back on standard
    // output and exits successfully, so that text must not be taken for a path. Any current git does the second
    // with an option it has never heard of, so the old behaviour can be reproduced without an old git.
    for option in ["--path-format=a-value-this-git-rejects", "--an-option-this-git-has-never-heard-of=absolute"] {
        let degraded = git_dirs_using(&linked, option).unwrap();
        assert_eq!(degraded.git_dir, real.git_dir, "{option}: the worktree's own directory is still found");
        assert_eq!(degraded.common_dir, degraded.git_dir, "{option}: the shared directory falls back to the git directory, not to what git printed");
    }
    force_remove(&linked);
    force_remove(&main);
}

// What `git rev-parse` prints is a directory only when it is one line holding an absolute path.
#[test]
fn only_a_single_absolute_path_is_taken_for_a_directory() {
    let absolute = if cfg!(windows) { "C:/repo/.git" } else { "/repo/.git" };
    assert_eq!(single_absolute_path(&format!("{absolute}\n")), Some(PathBuf::from(absolute)));
    assert_eq!(single_absolute_path(absolute), Some(PathBuf::from(absolute)));
    assert_eq!(single_absolute_path(&format!("--path-format=absolute\n{absolute}\n")), None, "an echoed option before the path");
    assert_eq!(single_absolute_path(&format!("{absolute}\n{absolute}\n")), None, "two lines");
    assert_eq!(single_absolute_path("--not-a-flag-git-knows=absolute\n"), None);
    assert_eq!(single_absolute_path(".git\n"), None, "a relative path");
    assert_eq!(single_absolute_path(""), None);
    assert_eq!(single_absolute_path("\n"), None);
}

// A record git printed that cannot be read is counted and reported, not dropped: a list that silently lost files
// would read as a complete one.
#[test]
fn a_record_git_printed_that_cannot_be_read_is_counted_and_not_hidden() {
    // one unreadable record of every kind that lists a file, and one of a kind git does not use for files
    let raw = b"# branch.head main\0? fine.txt\x001 .M too few fields\x002 R. too few fields\0u UU too few fields\0?no-space\0Z unknown\0? also-fine.txt\0";
    let (status, skipped) = parse_status(raw);
    assert_eq!(status.files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), ["fine.txt", "also-fine.txt"]);
    assert_eq!(status.total, 2);
    assert_eq!(skipped, 5);
}

// The notices are made in one place from what was found; the unreadable-entry notice must be among them.
#[test]
fn the_unreadable_entry_notice_reaches_the_status_beside_the_others() {
    let parsed = parse_status(b"# branch.head main\0? fine.txt\0Z unknown\0");
    let status = assemble_status(parsed, Some("a filter notice".to_string()), &["a nested repository notice".to_string()], true);
    assert_eq!(
        status.notices,
        [
            "a filter notice",
            "a nested repository notice",
            "1 entry git reported could not be read and is not listed.",
            "Some file names are not valid text: they are listed approximately and cannot be opened."
        ]
    );
    let clean = assemble_status(parse_status(b"? fine.txt\0"), None, &[], false);
    assert!(clean.notices.is_empty(), "{:?}", clean.notices);
}

#[test]
fn records_that_are_not_changes_are_not_counted_as_unreadable() {
    // `!` is an ignored file, and a header is not a record at all
    let (status, skipped) = parse_status(b"# branch.head main\0# branch.oid (initial)\0! ignored.txt\0? new.txt\0");
    assert_eq!((status.files.len(), skipped), (1, 0));
}

// The scan for nested repositories is cut at a size limit; a cut scan is taken to have found one, because saying so
// costs a notice and not saying so costs the truth.
#[test]
fn a_gitlink_scan_that_was_cut_is_taken_to_have_found_one() {
    let dir = temp_repo("gitlinkcap");
    assert!(!has_gitlinks(&dir).unwrap(), "the control: this repository records no nested repository");
    let cut = has_gitlinks_limited(&dir, 10);
    force_remove(&dir);
    assert!(cut.unwrap());
}

#[test]
fn the_notice_about_unreadable_entries_counts_them_and_is_absent_when_there_are_none() {
    assert_eq!(unreadable_notice(0), None);
    assert_eq!(unreadable_notice(1).as_deref(), Some("1 entry git reported could not be read and is not listed."));
    assert_eq!(unreadable_notice(3).as_deref(), Some("3 entries git reported could not be read and are not listed."));
}


// ---- what git starts is ended with it ----------------------------------------------------------------------
//
// A repository the owner trusts can name filter programs that git starts. A time limit that ends only git would
// leave one that hangs running, and every refresh would add another.

/// How long the stand-in's child waits before it writes the marker, and how long the test waits to be sure.
#[cfg(unix)]
const CHILD_DELAY_SECONDS: u64 = 3;
#[cfg(windows)]
const CHILD_DELAY_SECONDS: u64 = 7;

/// A program that starts a program of its own, which writes `marker` after a delay if it is left running, and then
/// waits for a long time itself.
fn a_program_with_a_child_that_writes_later(marker: &Path) -> Command {
    let marker = marker.to_string_lossy().replace('\\', "/");
    #[cfg(unix)]
    {
        let mut command = Command::new("sh");
        command.args(["-c", &format!("(sleep {CHILD_DELAY_SECONDS}; touch '{marker}') & sleep 60")]);
        command
    }
    #[cfg(windows)]
    {
        let inner = format!("Set-Content -Path \"{marker}.started\" -Value x; Start-Sleep {CHILD_DELAY_SECONDS}; Set-Content -Path \"{marker}\" -Value x");
        let mut command = Command::new("powershell");
        command.args([
            "-NoProfile",
            "-Command",
            &format!("Start-Process powershell -WindowStyle Hidden -ArgumentList '-NoProfile','-Command','{inner}'; Start-Sleep 60"),
        ]);
        command
    }
}

/// Waits until the child of `a_program_with_a_child_that_writes_later` has started (Windows only: it writes
/// `<marker>.started` first; on unix the half second the control already waits is enough).
fn wait_for_child_start(marker: &Path) {
    if cfg!(windows) {
        let started = PathBuf::from(format!("{}.started", marker.to_string_lossy()));
        let deadline = std::time::Instant::now() + Duration::from_secs(60);
        while !started.exists() && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(100));
        }
        let _ = std::fs::remove_file(&started);
    }
}

fn marker_for(tag: &str) -> PathBuf {
    let marker = std::env::temp_dir().join(format!("git-tree-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_file(&marker);
    let _ = std::fs::remove_file(format!("{}.started", marker.to_string_lossy()));
    marker
}

#[test]
fn the_control_ending_only_the_program_leaves_its_child_running() {
    let marker = marker_for("control");
    let mut child = piped(a_program_with_a_child_that_writes_later(&marker)).spawn().unwrap();
    // let the child start, then end the program alone, as a plain kill does
    std::thread::sleep(Duration::from_millis(500));
    wait_for_child_start(&marker);
    child.kill().unwrap();
    let _ = child.wait();
    std::thread::sleep(Duration::from_secs(CHILD_DELAY_SECONDS + 2));
    let survived = marker.exists();
    let _ = std::fs::remove_file(&marker);
    assert!(survived, "the control: a program ended on its own leaves what it started, or this test proves nothing");
}

#[test]
fn a_command_that_runs_past_its_time_limit_is_ended_with_everything_it_started() {
    let marker = marker_for("tree");
    let limit = Duration::from_millis(if cfg!(windows) { 2500 } else { 500 });
    let result = execute(piped(a_program_with_a_child_that_writes_later(&marker)), 1024, Duration::from_secs(5), limit);
    assert!(matches!(result, Err(GitError::Timeout(_))), "{:?}", result.map(|o| o.stdout));
    std::thread::sleep(Duration::from_secs(CHILD_DELAY_SECONDS + 2));
    let survived = marker.exists();
    let _ = std::fs::remove_file(&marker);
    assert!(!survived, "git was ended but a program it had started kept running and did its work");
}

/// Like `a_program_with_a_child_that_writes_later`, but the program also writes a great deal to its output, which
/// passes any small cap, before it waits.
fn a_program_that_floods_its_output_and_has_a_child_that_writes_later(marker: &Path) -> Command {
    let marker = marker.to_string_lossy().replace('\\', "/");
    #[cfg(unix)]
    {
        let mut command = Command::new("sh");
        command.args(["-c", &format!("(sleep {CHILD_DELAY_SECONDS}; touch '{marker}') & head -c 300000 /dev/zero | tr '\\0' x; sleep 60")]);
        command
    }
    #[cfg(windows)]
    {
        let inner = format!("Start-Sleep {CHILD_DELAY_SECONDS}; Set-Content -Path \"{marker}\" -Value x");
        let mut command = Command::new("powershell");
        command.args([
            "-NoProfile",
            "-Command",
            &format!("Start-Process powershell -WindowStyle Hidden -ArgumentList '-NoProfile','-Command','{inner}'; 1..4000 | ForEach-Object {{ 'x' * 100 }}; Start-Sleep 60"),
        ]);
        command
    }
}

#[test]
fn a_command_whose_output_passes_the_cap_is_ended_with_everything_it_started() {
    let marker = marker_for("cap");
    let result = execute(piped(a_program_that_floods_its_output_and_has_a_child_that_writes_later(&marker)), 1024, Duration::from_secs(5), Duration::from_secs(30)).expect("a flood past the cap is a capped result, not an error");
    assert!(result.capped, "the control: the output passed the cap");
    std::thread::sleep(Duration::from_secs(CHILD_DELAY_SECONDS + 2));
    let survived = marker.exists();
    let _ = std::fs::remove_file(&marker);
    assert!(!survived, "git was ended at the output cap but a program it had started kept running and did its work");
}

// The tree is ended with a signal that cannot be ignored. A program that ignores the polite one (and a filter is a
// program like any other) would otherwise carry on.
#[cfg(unix)]
#[test]
fn a_child_that_ignores_the_polite_signal_is_ended_too() {
    let marker = marker_for("sigterm");
    let marker_text = marker.to_string_lossy().replace('\\', "/");
    let mut command = Command::new("sh");
    command.args(["-c", &format!("(trap '' TERM; sleep {CHILD_DELAY_SECONDS}; touch '{marker_text}') & sleep 60")]);
    let result = execute(piped(command), 1024, Duration::from_secs(5), Duration::from_millis(500));
    assert!(matches!(result, Err(GitError::Timeout(_))), "{:?}", result.map(|o| o.stdout));
    std::thread::sleep(Duration::from_secs(CHILD_DELAY_SECONDS + 2));
    let survived = marker.exists();
    let _ = std::fs::remove_file(&marker);
    assert!(!survived, "a child that ignores SIGTERM kept running: the tree must be ended with SIGKILL");
}

// A bare repository has no working files, so `git status` has nothing to read there. It is named as a bare repository in
// plain words, and its linked worktrees are still listed so the owner can find where the work is.
#[test]
fn a_bare_repository_is_named_and_its_worktrees_are_listed() {
    let source = temp_repo("bare-source");
    let bare = std::env::temp_dir().join(format!("git-unit-{}-bare.git", std::process::id()));
    let linked = std::env::temp_dir().join(format!("git-unit-{}-bare-linked", std::process::id()));
    force_remove(&bare);
    force_remove(&linked);
    git_here(&source, &["clone", "-q", "--bare", ".", bare.to_str().unwrap()]);
    git_here(&bare, &["worktree", "add", "-q", "-b", "feature", linked.to_str().unwrap()]);

    assert_eq!(status(&bare).unwrap_err().to_string(), BARE_REPOSITORY);
    let listed = worktrees(&bare).expect("a bare repository's worktrees are listed");
    assert!(listed.worktrees.iter().any(|w| w.branch.as_deref() == Some("feature")), "{listed:?}");
    assert!(listed.branches.iter().any(|b| b == "main"), "{listed:?}");
    // an ordinary repository still says what it said before
    assert!(status(&source).is_ok());

    force_remove(&source);
    force_remove(&bare);
    force_remove(&linked);
}
