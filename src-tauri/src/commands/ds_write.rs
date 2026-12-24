//! The one path by which Dream Command writes to Dream Studio (ADR 0012, work order 8ea9c051).
//!
//! A write is a Dream Studio command (`ds ...`) that the caller names, run once, and then **read back**: it is done only
//! when the caller's own read of Dream Studio's database shows it. Dream Command never writes with SQL, and never takes
//! "the command exited 0" or "the command printed ok" as proof, because that is exactly what failed on 2026-10-21
//! (`ds design-brief create` said it had created a brief and wrote no row: Dream Studio defect 96f43f40). Every way a
//! write can go wrong ends in a [`WriteFailure`] that says which, and nothing else is ever reported as done.
//!
//! What this module is not: it is not a Tauri command, and nothing the webview sends reaches it. It starts a program, and
//! the webview must not be able to choose which program or which arguments, so the first write the webview can ask for
//! will be its own typed command that builds the arguments here, in Rust, from values it checks (ADR 0012).
//!
//! **A read-back must identify this write.** A read-back that asks "is there a row named X" is fooled by yesterday's row
//! named X: a `ds` that exits 0 and writes nothing would be confirmed. So every write carries a [`Token`], a value that is
//! unique to this write, which the caller puts in the arguments (the name, the content, the key) and looks for in its
//! read-back; `write_confirmed` refuses to start a write whose arguments do not contain it. That is all it checks: that the
//! token's text is part of some argument. It cannot know that the caller's read-back looks for it, or that the token is
//! in the argument that matters, so a read-back that ignores the token is still fooled by an earlier record. The token is
//! made by `write_confirmed` itself and lent to the two closures the caller gives it, one that builds the arguments and one
//! that reads the write back; it cannot be cloned and is never handed out as a value, so a caller cannot choose a token,
//! and a retry (a new call) can never reuse the token of a write that failed (the record the failed write left behind
//! would confirm a retry whose `ds` lied).
//! A caller can still keep a token's text and look for it in a later write's read-back; that reaches a stale record by another
//! door, and is the same limit: a read-back that does not look for its own write's token.
//!
//! The cost of a write is a process start (the venv's `ds`, which starts Python), measured in ADR 0012: [`Confirmed`]
//! carries what each write and each read-back took, so the cost stays visible instead of assumed.
//!
//! Also true, and the first typed write must take them into account:
//! - `ds` is started with the app's own environment (as a shell of the owner's would), not a scrubbed one.
//! - No `--` is put before the caller's arguments: a value that could begin with a dash must be checked by the caller or
//!   placed after a `--` of its own.
//! - What happens to a helper that `ds` leaves running differs by platform: on Windows the job object that holds `ds` is
//!   closed when the run ends, which ends the helper (a write it finishes later is lost, and so not confirmed); on Unix the
//!   helper is left alone and may finish the write while the read-back is still trying (confirmed, correctly). A helper
//!   that holds `ds`'s output open also leaves two reader threads behind, which end when it lets go.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::process_tree::ProcessTree;

/// How long `ds` may run before it is ended, with everything it started.
pub const COMMAND_TIMEOUT: Duration = Duration::from_secs(30);
/// How long a write is read back for, when the first read does not show it yet (a projection can lag).
pub const READ_BACK_WAIT: Duration = Duration::from_secs(3);
/// The time between two reads of the same write.
pub const READ_BACK_POLL: Duration = Duration::from_millis(100);
/// The most of each of `ds`'s output streams that is kept; the rest is read and thrown away, so `ds` never blocks on a
/// full pipe and a flood of output cannot fill memory.
const KEPT_BYTES: usize = 64 * 1024;
/// How long to wait for `ds`'s output to end once `ds` has exited: something it started can still hold the pipe.
const OUTPUT_WAIT: Duration = Duration::from_secs(2);
/// The most characters of what `ds` said that go into a message.
const SAID_CHARACTERS: usize = 400;
/// How long [`row_exists`] waits for a database another process holds locked. The database is opened with a longer wait
/// for the dashboard's sake; a read-back that waited that long would make `READ_BACK_WAIT` mean nothing.
const ROW_EXISTS_BUSY_WAIT: Duration = Duration::from_millis(1000);

/// Where Dream Studio is and how it is run: the home directory it keeps its state in, and the program that is its
/// command line. Both are fixed by Dream Command (nothing from the webview), and the program is the one inside Dream
/// Studio's own installation, not whatever `ds` happens to be first on the PATH.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DreamStudio {
    home: PathBuf,
    program: PathBuf,
}

impl DreamStudio {
    /// The Dream Studio installed for this user: `~/.dream-studio`, the same home the read-only bridge reads.
    pub fn locate() -> Result<DreamStudio, WriteFailure> {
        let home = std::env::var_os("USERPROFILE")
            .or_else(|| std::env::var_os("HOME"))
            .ok_or_else(|| WriteFailure::DreamStudioMissing("the home directory cannot be found".into()))?;
        DreamStudio::in_home(PathBuf::from(home).join(".dream-studio"))
    }

    /// The Dream Studio installed in `home`: its command line is the one in its own virtual environment.
    pub fn in_home(home: PathBuf) -> Result<DreamStudio, WriteFailure> {
        let scripts = if cfg!(windows) { Path::new("Scripts").join("ds.exe") } else { Path::new("bin").join("ds") };
        let program = home.join("app").join("current").join("venv").join(scripts);
        DreamStudio::with_program(home, program)
    }

    /// Dream Studio with its state in `home` and its command line at `program`, which must be a file.
    pub fn with_program(home: PathBuf, program: PathBuf) -> Result<DreamStudio, WriteFailure> {
        match std::fs::metadata(&program) {
            Ok(meta) if meta.is_file() => Ok(DreamStudio { home, program }),
            Ok(_) => Err(WriteFailure::DreamStudioMissing(format!("{} is not a file", program.display()))),
            Err(e) => Err(WriteFailure::DreamStudioMissing(format!("{}: {e}", program.display()))),
        }
    }

    /// The directory Dream Studio keeps its state in.
    pub fn home(&self) -> &Path {
        &self.home
    }
}

/// A value that is unique to one write. The caller puts it in the write's arguments and looks for it in its read-back, so
/// an earlier record cannot be taken for this write. It is made of the clock, the process and a counter: it is unique,
/// not secret, and nothing depends on it being unguessable. It is made only by `write_confirmed` (there is no public
/// constructor), is not `Clone`, and is lent to the caller's closures as a reference: one token is one write, so a write
/// that failed after leaving its record cannot be retried under the same token, whose leftover record would confirm a
/// retry that wrote nothing.
#[derive(Debug, PartialEq, Eq)]
pub struct Token(String);

impl Token {
    fn new() -> Token {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        Token(format!("dc-{nanos:x}-{:x}-{:x}", std::process::id(), COUNTER.fetch_add(1, Ordering::Relaxed)))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for Token {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// The limits of one write. The defaults are the ones the app uses; tests use shorter ones.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub timeout: Duration,
    pub read_back_wait: Duration,
    pub read_back_poll: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Limits { timeout: COMMAND_TIMEOUT, read_back_wait: READ_BACK_WAIT, read_back_poll: READ_BACK_POLL }
    }
}

/// A write that was read back, and what it cost.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Confirmed {
    /// Milliseconds from starting `ds` to its exit.
    pub command_ms: u64,
    /// Milliseconds from the first read-back to the one that showed the write.
    pub read_back_ms: u64,
    /// How many times the write was read before it showed.
    pub reads: u32,
}

/// Every way a write is not done. There is no "probably".
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WriteFailure {
    /// Dream Studio's command line is not where it is installed, so nothing was started.
    DreamStudioMissing(String),
    /// The write was not started: no command was named, or the system would not start the program.
    NotStarted(String),
    /// `ds` ran and exited with a failure (`None`: it was ended by a signal). Nothing was read back.
    CommandFailed { code: Option<i32>, said: String },
    /// `ds` did not finish in time and was ended, with everything it had started. Whether it wrote is not known.
    TimedOut { seconds: u64 },
    /// `ds` exited with success, and reading Dream Studio's database did not show the write. This is what a write that
    /// is silently dropped looks like (defect 96f43f40): what `ds` said is in the message so the owner can see it.
    NotConfirmed { said: String },
    /// `ds` exited with success, and the read-back itself failed every time it was tried.
    ReadBackFailed { error: String, said: String },
}

impl std::fmt::Display for WriteFailure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WriteFailure::DreamStudioMissing(detail) => {
                write!(f, "Dream Studio's command line was not found ({detail}), so nothing was written")
            }
            WriteFailure::NotStarted(detail) => write!(f, "the write was not started: {detail}"),
            WriteFailure::CommandFailed { code, said } => {
                let how = match code {
                    Some(code) => format!("Dream Studio refused the write (exit code {code})"),
                    None => "Dream Studio's command was ended before it finished".to_string(),
                };
                if said.is_empty() {
                    write!(f, "{how}; it said nothing")
                } else {
                    write!(f, "{how}: {said}")
                }
            }
            WriteFailure::TimedOut { seconds } => write!(
                f,
                "Dream Studio did not finish within {seconds} seconds and was ended; the write may or may not have happened, and it was not confirmed"
            ),
            WriteFailure::NotConfirmed { said } => {
                let words = if said.is_empty() { "it said nothing".to_string() } else { format!("it said: {said}") };
                write!(f, "Dream Studio reported success, but reading it back found no such write, so it is not confirmed and is shown as failed ({words})")
            }
            WriteFailure::ReadBackFailed { error, .. } => {
                write!(f, "the write could not be read back ({error}), so it is not confirmed and is shown as failed")
            }
        }
    }
}

impl std::error::Error for WriteFailure {}

/// Runs the Dream Studio command that `build_args` builds (everything after `ds`: a subcommand and its arguments, never a
/// shell line), and then reads the write back with `read_back` until it shows or `limits.read_back_wait` has passed.
///
/// `read_back` answers `Ok(true)` when Dream Studio's database shows the write, `Ok(false)` when it does not (yet), and
/// `Err` when it could not be read. It is the caller's, because only the caller knows what the write should have left
/// behind; it must read Dream Studio's database read-only (the bridge's `open_db_at`, or [`row_exists`]), and it should look
/// for the text of `token`, which the arguments must contain: a write whose arguments do not is not started. Reads are repeated for
/// up to `limits.read_back_wait`; a single read is not interrupted, so a read-back that blocks (a locked database) can take
/// longer than that, and [`row_exists`] limits its own wait to one second.
///
/// A write is `Ok` only when `ds` exited with 0 **and** a read-back said `Ok(true)`. A command that failed is never read
/// back: whatever is found would be an earlier record, not this write.
pub fn write_confirmed(
    ds: &DreamStudio,
    limits: &Limits,
    build_args: impl FnOnce(&Token) -> Vec<String>,
    mut read_back: impl FnMut(&Token) -> Result<bool, String>,
) -> Result<Confirmed, WriteFailure> {
    // the token of this write, made here: the caller is lent it, and can neither choose it nor keep it for another write
    let token = Token::new();
    let owned = build_args(&token);
    let args: Vec<&str> = owned.iter().map(String::as_str).collect();
    if matches!(args.first(), None | Some(&"")) {
        return Err(WriteFailure::NotStarted("no Dream Studio command was named".into()));
    }
    if !args.iter().any(|arg| arg.contains(token.as_str())) {
        return Err(WriteFailure::NotStarted(
            "the write's arguments do not carry its token, so a read-back could not tell this write from an earlier one".into(),
        ));
    }
    let ran = run_ds(ds, &args, limits.timeout)?;
    let command_ms = millis(ran.elapsed);
    if ran.code != Some(0) {
        return Err(WriteFailure::CommandFailed { code: ran.code, said: ran.said() });
    }

    let first_read = Instant::now();
    let deadline = first_read + limits.read_back_wait;
    let mut reads = 0u32;
    let mut last_error: Option<String>;
    loop {
        reads += 1;
        match read_back(&token) {
            Ok(true) => return Ok(Confirmed { command_ms, read_back_ms: millis(first_read.elapsed()), reads }),
            Ok(false) => last_error = None,
            Err(error) => last_error = Some(error),
        }
        let now = Instant::now();
        if now >= deadline {
            break;
        }
        std::thread::sleep(limits.read_back_poll.min(deadline - now));
    }
    Err(match last_error {
        Some(error) => WriteFailure::ReadBackFailed { error, said: ran.said() },
        None => WriteFailure::NotConfirmed { said: ran.said() },
    })
}

/// A read-back for the common case: whether `sql`, a query that selects one row, finds one in the Dream Studio database
/// file at `database`, read-only. `sql` is written by Dream Command, with `?` for anything that varies.
pub fn row_exists(database: &Path, sql: &str, parameters: &[&dyn rusqlite::ToSql]) -> Result<bool, String> {
    let connection = super::db::open_db_at(database)?;
    connection.busy_timeout(ROW_EXISTS_BUSY_WAIT).map_err(|e| format!("the read-back could not be set up: {e}"))?;
    let mut statement = connection.prepare(sql).map_err(|e| format!("the read-back could not be prepared: {e}"))?;
    statement.exists(parameters).map_err(|e| format!("the read-back failed: {e}"))
}

fn millis(elapsed: Duration) -> u64 {
    u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)
}

struct Ran {
    code: Option<i32>,
    /// From starting `ds` to its exit, not counting the wait for its output.
    elapsed: Duration,
    stdout: String,
    stderr: String,
}

impl Ran {
    /// What `ds` said, on one line and cut short: its answer first (it prints its verdict on stdout), then its warnings.
    fn said(&self) -> String {
        let parts: Vec<String> = [&self.stdout, &self.stderr]
            .iter()
            // control characters (an escape sequence in a warning, a bell) are not shown as they are
            .map(|text| text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" "))
            .filter(|text| !text.is_empty())
            .collect();
        let joined = parts.join(" | ");
        if joined.chars().count() > SAID_CHARACTERS {
            let cut: String = joined.chars().take(SAID_CHARACTERS).collect();
            format!("{cut}...")
        } else {
            joined
        }
    }
}

/// Reads `source` to its end on a thread of its own, keeping the first `KEPT_BYTES`. It keeps reading past that, so
/// the program writing to it is never blocked by a full pipe. The receiver gets a message when the stream has ended.
fn drain(mut source: impl Read + Send + 'static) -> (Arc<Mutex<Vec<u8>>>, mpsc::Receiver<()>) {
    let kept = Arc::new(Mutex::new(Vec::new()));
    let (ended, wait) = mpsc::channel();
    let sink = Arc::clone(&kept);
    std::thread::spawn(move || {
        let mut chunk = [0u8; 16 * 1024];
        loop {
            match source.read(&mut chunk) {
                Ok(0) => break,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => break,
                Ok(n) => {
                    let mut kept = sink.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
                    let room = KEPT_BYTES.saturating_sub(kept.len());
                    kept.extend_from_slice(&chunk[..n.min(room)]);
                }
            }
        }
        let _ = ended.send(());
    });
    (kept, wait)
}

fn taken(kept: &Arc<Mutex<Vec<u8>>>, ended: &mpsc::Receiver<()>, until: Instant) -> String {
    // Whatever was read when the wait ends is what is said: a program that holds the pipe open does not hold the answer.
    let _ = ended.recv_timeout(until.saturating_duration_since(Instant::now()));
    let bytes = kept.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    String::from_utf8_lossy(&bytes).into_owned()
}

/// Starts `ds --home <home> <args...>` (stdin closed, no shell), waits for it for at most `timeout`, and ends it with
/// everything it started if it runs longer.
fn run_ds(ds: &DreamStudio, args: &[&str], timeout: Duration) -> Result<Ran, WriteFailure> {
    let mut command = Command::new(&ds.program);
    command.arg("--home").arg(&ds.home).args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW: no console window flashes up
    }
    ProcessTree::prepare(&mut command);
    let started = Instant::now();
    let mut child = command.spawn().map_err(|e| WriteFailure::NotStarted(format!("{}: {e}", ds.program.display())))?;
    // `ds` starts Python, and can start more: ending it alone would leave them running.
    let tree = ProcessTree::adopt(&child);
    let (stdout, stdout_ended) = drain(child.stdout.take().expect("stdout is piped"));
    let (stderr, stderr_ended) = drain(child.stderr.take().expect("stderr is piped"));

    let deadline = Instant::now() + timeout;
    let code = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.code(),
            Ok(None) => {}
            Err(e) => {
                tree.kill();
                let _ = child.kill();
                let _ = child.wait();
                return Err(WriteFailure::NotStarted(format!("waiting for Dream Studio failed: {e}")));
            }
        }
        if Instant::now() > deadline {
            tree.kill();
            let _ = child.kill();
            let _ = child.wait();
            return Err(WriteFailure::TimedOut { seconds: timeout.as_secs() });
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    let elapsed = started.elapsed();
    let until = Instant::now() + OUTPUT_WAIT;
    Ok(Ran { code, elapsed, stdout: taken(&stdout, &stdout_ended, until), stderr: taken(&stderr, &stderr_ended, until) })
}

/// Checks a fixed Dream Studio help command for a capability without exposing program or
/// argument choice to the webview. The caller supplies only Rust-owned constant arguments.
pub(crate) fn supports_flag(ds: &DreamStudio, args: &[&str], flag: &str) -> Result<bool, WriteFailure> {
    let ran = run_ds(ds, args, Duration::from_secs(5))?;
    if ran.code != Some(0) {
        return Err(WriteFailure::CommandFailed { code: ran.code, said: ran.said() });
    }
    Ok(ran.stdout.contains(flag))
}

/// Replays a request id already committed by Dream Studio. The caller must read the durable
/// request from authority and confirm its event marker after this command returns.
pub(crate) fn run_existing_request(ds: &DreamStudio, args: &[String]) -> Result<(), WriteFailure> {
    let borrowed: Vec<&str> = args.iter().map(String::as_str).collect();
    let ran = run_ds(ds, &borrowed, COMMAND_TIMEOUT)?;
    if ran.code != Some(0) {
        return Err(WriteFailure::CommandFailed { code: ran.code, said: ran.said() });
    }
    Ok(())
}
