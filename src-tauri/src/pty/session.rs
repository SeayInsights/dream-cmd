//! The Rust-owned PTY session manager (ADR 0006).
//!
//! It knows nothing about Tauri or the webview: commands go in as method calls and events come out
//! through a sink, with plain types, so the same code can later sit behind a separate process (ADR 0005)
//! and so tests can drive it directly against the real operating system PTY (ConPTY on Windows).
//!
//! What it guarantees:
//! - Output reaches the sink in order and is never decoded, so the terminal sees exactly the bytes the
//!   program wrote.
//! - The exit event is the last event a session emits, and it is emitted exactly once, even when a kill
//!   races the program ending on its own.
//! - The reader stops while the receiver is `HIGH_WATER_BYTES` behind and resumes as it acknowledges,
//!   so a program that floods output cannot grow memory without limit.
//! - At most `MAX_SESSIONS` sessions exist at once.

use std::collections::HashMap;
use std::fmt;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use portable_pty::{native_pty_system, ChildKiller, CommandBuilder, MasterPty, PtySize};

/// Most terminals open at once. Each is a process and a thread pair, and ADR 0002 keeps memory small.
pub const MAX_SESSIONS: usize = 16;
/// Bytes read from the program in one go, and so the largest output event.
pub const READ_CHUNK_BYTES: usize = 16 * 1024;
/// Output sent but not yet acknowledged at which the reader pauses.
pub const HIGH_WATER_BYTES: usize = 1024 * 1024;
const MAX_ROWS: u16 = 1000;
const MAX_COLS: u16 = 1000;
/// How long a session that has ended waits, with no output moving in either direction, before it gives up on the
/// rest of its output being read. A receiver that keeps acknowledging is waited for as long as it takes. A receiver
/// that has gone for good is not what this is for (a page that reloads or a window that closes ends its sessions);
/// it is for one that is alive but stuck, and a webview busy rendering a megabyte can be silent for a couple of seconds.
const DRAIN_TIMEOUT: Duration = Duration::from_secs(5);
/// How long a killed session may take to end before it is released anyway.
const KILL_GRACE: Duration = Duration::from_secs(3);

/// A Windows Job Object that holds a session's whole process tree, so ending the session ends everything
/// the shell started, and so nothing is left behind if the app itself dies (the job's handle closes with
/// it). TerminateProcess on the shell alone, which is all a plain kill does, leaves its children running.
#[cfg(windows)]
mod job {
    use std::mem::{size_of, zeroed};
    use std::os::windows::io::RawHandle;
    use std::ptr::null;

    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject,
        TerminateJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    };

    pub struct Job(HANDLE);

    // A job handle is only ever used through the thread-safe Win32 calls below.
    unsafe impl Send for Job {}
    unsafe impl Sync for Job {}

    impl Job {
        /// A job that kills its processes when closed, with the given process in it. None if Windows refuses,
        /// in which case the session still works and only loses the tree-kill.
        pub fn holding(process: RawHandle) -> Option<Job> {
            unsafe {
                let handle = CreateJobObjectW(null(), null());
                if handle.is_null() {
                    return None;
                }
                let job = Job(handle);
                if !job.set_kill_on_close(true) || AssignProcessToJobObject(handle, process as HANDLE) == 0 {
                    return None;
                }
                Some(job)
            }
        }

        fn set_kill_on_close(&self, on: bool) -> bool {
            unsafe {
                let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = zeroed();
                if on {
                    info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                }
                SetInformationJobObject(
                    self.0,
                    JobObjectExtendedLimitInformation,
                    &info as *const _ as *const core::ffi::c_void,
                    size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                ) != 0
            }
        }

        /// Ends every process in the job.
        pub fn terminate(&self) {
            unsafe {
                TerminateJobObject(self.0, 1);
            }
        }

        /// Lets the processes outlive the job: used when the shell ended on its own, so a program the user
        /// left running on purpose is not killed behind their back.
        pub fn disarm(&self) {
            self.set_kill_on_close(false);
        }
    }

    impl Drop for Job {
        fn drop(&mut self) {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}

/// What a session reports: bytes the program wrote, then, last, that it ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PtyEvent {
    Output(Vec<u8>),
    Exit { code: Option<i32> },
}

pub type Sink = Arc<dyn Fn(PtyEvent) + Send + Sync + 'static>;

/// What to run. The webview never supplies one of these: the Tauri commands build it for the shell the app picks (see `default_shell`).
#[derive(Debug, Clone)]
pub struct SpawnSpec {
    pub program: String,
    pub args: Vec<String>,
    pub cwd: Option<PathBuf>,
    pub rows: u16,
    pub cols: u16,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PtyError {
    UnknownSession(u32),
    TooManySessions(usize),
    InvalidSize { rows: u16, cols: u16 },
    Spawn(String),
    Io(String),
}

impl fmt::Display for PtyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PtyError::UnknownSession(id) => write!(f, "no such session: {id}"),
            PtyError::TooManySessions(max) => write!(f, "too many terminals open ({max})"),
            PtyError::InvalidSize { rows, cols } => write!(f, "invalid terminal size {rows} rows by {cols} columns"),
            PtyError::Spawn(why) => write!(f, "could not start the terminal: {why}"),
            PtyError::Io(why) => write!(f, "terminal error: {why}"),
        }
    }
}

impl std::error::Error for PtyError {}

/// Tracks output sent and not yet acknowledged, and lets the reader wait while too much is outstanding.
struct Flow {
    state: Mutex<FlowState>,
    changed: Condvar,
}

struct FlowState {
    unacked: usize,
    closed: bool,
    /// Bytes sent plus bytes acknowledged, ever: it only goes up, so a change means the output is still moving.
    moved: u64,
}

impl Flow {
    fn new() -> Self {
        Self { state: Mutex::new(FlowState { unacked: 0, closed: false, moved: 0 }), changed: Condvar::new() }
    }

    /// Blocks while too much is unacknowledged. Returns false if the session was closed meanwhile.
    fn wait_for_room(&self) -> bool {
        let mut state = self.state.lock().unwrap();
        while state.unacked >= HIGH_WATER_BYTES && !state.closed {
            state = self.changed.wait(state).unwrap();
        }
        !state.closed
    }

    fn sent(&self, bytes: usize) {
        let mut state = self.state.lock().unwrap();
        state.unacked = state.unacked.saturating_add(bytes);
        state.moved = state.moved.saturating_add(bytes as u64);
    }

    fn ack(&self, bytes: usize) {
        let mut state = self.state.lock().unwrap();
        let before = state.unacked;
        state.unacked = state.unacked.saturating_sub(bytes);
        state.moved = state.moved.saturating_add((before - state.unacked) as u64);
        self.changed.notify_all();
    }

    /// How much output has moved, in either direction, since the start. Compared with an earlier reading, it says
    /// whether anything has happened in between.
    fn moved(&self) -> u64 {
        self.state.lock().unwrap().moved
    }

    fn close(&self) {
        self.state.lock().unwrap().closed = true;
        self.changed.notify_all();
    }
}

struct Session {
    /// Who opened it (the label of the webview that did), so a page that goes away takes its terminals with it.
    owner: String,
    sink: Sink,
    exit_sent: AtomicBool,
    kill_requested: AtomicBool,
    #[cfg(windows)]
    job: Option<job::Job>,
    master: Mutex<Option<Box<dyn MasterPty + Send>>>,
    writer: Mutex<Option<Box<dyn Write + Send>>>,
    killer: Mutex<Box<dyn ChildKiller + Send + Sync>>,
    flow: Arc<Flow>,
}

impl Session {
    /// Drops the master and the writer, which closes the pseudo-console and so ends the reader's read.
    fn close_terminal(&self) {
        self.writer.lock().unwrap().take();
        self.master.lock().unwrap().take();
    }

    /// Reports that the program ended, once, whoever gets here first (the waiter or a kill's watchdog).
    fn emit_exit(&self, code: Option<i32>) {
        if !self.exit_sent.swap(true, Ordering::SeqCst) {
            (self.sink)(PtyEvent::Exit { code });
        }
    }
}

type Sessions = Arc<Mutex<HashMap<u32, Arc<Session>>>>;

pub struct PtyManager {
    sessions: Sessions,
    next_id: Mutex<u32>,
}

impl Default for PtyManager {
    fn default() -> Self {
        Self::new()
    }
}

fn check_size(rows: u16, cols: u16) -> Result<(), PtyError> {
    if rows == 0 || cols == 0 || rows > MAX_ROWS || cols > MAX_COLS {
        return Err(PtyError::InvalidSize { rows, cols });
    }
    Ok(())
}

impl PtyManager {
    pub fn new() -> Self {
        Self { sessions: Arc::new(Mutex::new(HashMap::new())), next_id: Mutex::new(1) }
    }

    pub fn count(&self) -> usize {
        self.sessions.lock().unwrap().len()
    }

    fn session(&self, id: u32) -> Result<Arc<Session>, PtyError> {
        self.sessions.lock().unwrap().get(&id).cloned().ok_or(PtyError::UnknownSession(id))
    }

    /// Starts a program in a new PTY and returns the session id. Nothing is left behind on failure.
    pub fn spawn(&self, spec: SpawnSpec, sink: Sink) -> Result<u32, PtyError> {
        self.spawn_owned("", spec, sink)
    }

    /// Like `spawn`, for a session that belongs to `owner`: `kill_owned_by` ends it.
    pub fn spawn_owned(&self, owner: &str, spec: SpawnSpec, sink: Sink) -> Result<u32, PtyError> {
        check_size(spec.rows, spec.cols)?;
        if let Some(dir) = &spec.cwd {
            if !dir.is_dir() {
                let why = if dir.exists() { "is not a directory" } else { "does not exist" };
                return Err(PtyError::Spawn(format!("the working directory {why}: {}", dir.display())));
            }
        }

        // The map is locked from the cap check to the insert, so two spawns cannot both take the last slot.
        let mut sessions = self.sessions.lock().unwrap();
        if sessions.len() >= MAX_SESSIONS {
            return Err(PtyError::TooManySessions(MAX_SESSIONS));
        }

        let pair = native_pty_system()
            .openpty(PtySize { rows: spec.rows, cols: spec.cols, pixel_width: 0, pixel_height: 0 })
            .map_err(|e| PtyError::Spawn(e.to_string()))?;
        let mut command = CommandBuilder::new(&spec.program);
        command.args(&spec.args);
        if let Some(dir) = &spec.cwd {
            command.cwd(dir);
        }
        #[cfg(not(windows))]
        {
            command.env("TERM", "xterm-256color");
            command.env("COLORTERM", "truecolor");
        }
        let mut child = pair.slave.spawn_command(command).map_err(|e| PtyError::Spawn(e.to_string()))?;
        // The program holds the slave side now; keeping ours would stop the reader from ever seeing the end.
        drop(pair.slave);
        let reader = pair.master.try_clone_reader().map_err(|e| PtyError::Spawn(e.to_string()))?;
        let writer = pair.master.take_writer().map_err(|e| PtyError::Spawn(e.to_string()))?;

        let flow = Arc::new(Flow::new());
        let session = Arc::new(Session {
            owner: owner.to_string(),
            sink: Arc::clone(&sink),
            exit_sent: AtomicBool::new(false),
            kill_requested: AtomicBool::new(false),
            #[cfg(windows)]
            job: child.as_raw_handle().and_then(job::Job::holding),
            master: Mutex::new(Some(pair.master)),
            writer: Mutex::new(Some(writer)),
            killer: Mutex::new(child.clone_killer()),
            flow: Arc::clone(&flow),
        });

        let id = {
            let mut next = self.next_id.lock().unwrap();
            let id = *next;
            *next += 1;
            id
        };
        sessions.insert(id, Arc::clone(&session));
        drop(sessions);

        let (drained_tx, drained_rx) = mpsc::channel::<()>();
        spawn_reader(id, reader, Arc::clone(&flow), Arc::clone(&sink), drained_tx);

        let registry = Arc::clone(&self.sessions);
        std::thread::Builder::new()
            .name(format!("pty-waiter-{id}"))
            .spawn(move || {
                // A program ended by a signal has no exit code: portable-pty fills one in (1), which would be
                // shown as if the program had chosen it.
                let code = child.wait().ok().and_then(|status| match status.signal() {
                    Some(_) => None,
                    None => Some(status.exit_code() as i32),
                });
                #[cfg(windows)]
                if !session.kill_requested.load(Ordering::SeqCst) {
                    if let Some(job) = &session.job {
                        job.disarm();
                    }
                }
                session.close_terminal();
                // Give the reader the chance to deliver what the program wrote last. The session stays in the
                // registry meanwhile, because a receiver that is behind catches up by acknowledging, and an
                // acknowledgement to a session that is gone would leave the reader paused until the tail was
                // dropped. The wait is for a stall, not for a total time: it ends when nothing has moved for
                // DRAIN_TIMEOUT, so a receiver that is slow but alive gets all of its output.
                wait_for_drain(&drained_rx, &session.flow, DRAIN_TIMEOUT);
                // Out of the registry before the exit is reported, so a caller that sees the exit also sees the
                // slot free.
                registry.lock().unwrap().remove(&id);
                session.emit_exit(code);
            })
            .map_err(|e| PtyError::Spawn(e.to_string()))?;

        Ok(id)
    }

    pub fn write(&self, id: u32, data: &[u8]) -> Result<(), PtyError> {
        let session = self.session(id)?;
        let mut writer = session.writer.lock().unwrap();
        let writer = writer.as_mut().ok_or(PtyError::UnknownSession(id))?;
        writer.write_all(data).and_then(|_| writer.flush()).map_err(|e| PtyError::Io(e.to_string()))
    }

    pub fn resize(&self, id: u32, rows: u16, cols: u16) -> Result<(), PtyError> {
        let session = self.session(id)?;
        check_size(rows, cols)?;
        let master = session.master.lock().unwrap();
        let master = master.as_ref().ok_or(PtyError::UnknownSession(id))?;
        master.resize(PtySize { rows, cols, pixel_width: 0, pixel_height: 0 }).map_err(|e| PtyError::Io(e.to_string()))
    }

    /// The receiver has taken `bytes` more of the output. Over-acknowledging is harmless: it cannot go below zero.
    pub fn ack(&self, id: u32, bytes: usize) -> Result<(), PtyError> {
        self.session(id)?.flow.ack(bytes);
        Ok(())
    }

    /// Ends the program. The session is removed, and its exit reported, when the program has gone.
    ///
    /// This is best effort and does not report whether the kill call itself worked, because it cannot
    /// be trusted to: portable-pty 0.9.0 on Windows has the success test inverted and returns an error
    /// (a stale OS error) when TerminateProcess succeeds. The pseudo-console is closed as well, which
    /// ends the program's attached processes, and a watchdog releases the session and reports its exit
    /// if the program is still there after KILL_GRACE, so a kill can never leave a session behind. On
    /// Windows the whole process tree is ended through the session's job object; if the shell ended on its
    /// own instead, what it started is left running.
    pub fn kill(&self, id: u32) -> Result<(), PtyError> {
        let session = self.session(id)?;
        // A paused reader must not wait for an acknowledgement that will never come.
        session.flow.close();
        session.kill_requested.store(true, Ordering::SeqCst);
        #[cfg(windows)]
        if let Some(job) = &session.job {
            job.terminate();
        }
        let _ = session.killer.lock().unwrap().kill();
        session.close_terminal();

        let registry = Arc::clone(&self.sessions);
        let _ = std::thread::Builder::new().name(format!("pty-watchdog-{id}")).spawn(move || {
            std::thread::sleep(KILL_GRACE);
            let still_there = registry.lock().unwrap().remove(&id).is_some();
            if still_there {
                session.emit_exit(None);
            }
        });
        Ok(())
    }

    /// Ends every session `owner` opened. A page that reloads has lost its channels and its session ids, so
    /// what it opened could never be written to, acknowledged or closed again.
    pub fn kill_owned_by(&self, owner: &str) {
        let ids: Vec<u32> =
            self.sessions.lock().unwrap().iter().filter(|(_, s)| s.owner == owner).map(|(id, _)| *id).collect();
        for id in ids {
            let _ = self.kill(id);
        }
    }

    pub fn kill_all(&self) {
        let ids: Vec<u32> = self.sessions.lock().unwrap().keys().copied().collect();
        for id in ids {
            let _ = self.kill(id);
        }
    }
}

/// Waits until the reader has delivered everything (`drained`), or until the receiver has been silent for `stall`: no
/// output sent and none acknowledged in that time. A receiver that keeps acknowledging, however slowly, is waited for as
/// long as it takes. When it goes quiet the flow is closed, which ends a reader that is paused waiting for it.
fn wait_for_drain(drained: &mpsc::Receiver<()>, flow: &Flow, stall: Duration) {
    let mut seen = flow.moved();
    loop {
        match drained.recv_timeout(stall) {
            Ok(()) | Err(mpsc::RecvTimeoutError::Disconnected) => return,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                let now = flow.moved();
                if now == seen {
                    flow.close();
                    return;
                }
                seen = now;
            }
        }
    }
}

fn spawn_reader(id: u32, mut reader: Box<dyn Read + Send>, flow: Arc<Flow>, sink: Sink, drained: mpsc::Sender<()>) {
    let _ = std::thread::Builder::new().name(format!("pty-reader-{id}")).spawn(move || {
        let mut buffer = vec![0u8; READ_CHUNK_BYTES];
        loop {
            if !flow.wait_for_room() {
                break;
            }
            match reader.read(&mut buffer) {
                Ok(0) => break,
                Ok(n) => {
                    flow.sent(n);
                    sink(PtyEvent::Output(buffer[..n].to_vec()));
                }
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
        }
        let _ = drained.send(());
    });
}

/// The shell the app starts, as a program name or path: PowerShell on Windows, `$SHELL` or `/bin/sh` elsewhere.
/// Not configurable from the webview.
pub fn default_shell() -> String {
    #[cfg(windows)]
    {
        // PowerShell 7 if it is installed, else the PowerShell every supported Windows has.
        let found = std::env::var_os("PATH").and_then(|paths| {
            std::env::split_paths(&paths).map(|dir| dir.join("pwsh.exe")).find(|candidate| candidate.is_file())
        });
        found.map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|| "powershell.exe".to_string())
    }
    #[cfg(not(windows))]
    {
        match std::env::var("SHELL") {
            Ok(shell) if shell.starts_with('/') && std::path::Path::new(&shell).is_file() => shell,
            _ => "/bin/sh".to_string(),
        }
    }
}

pub fn default_shell_spec(cwd: Option<PathBuf>, rows: u16, cols: u16) -> SpawnSpec {
    SpawnSpec { program: default_shell(), args: Vec::new(), cwd, rows, cols }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    const STALL: Duration = Duration::from_millis(250);

    /// Whether the flow has been closed, without waiting: a closed flow answers `false` at once.
    fn closed(flow: &Flow) -> bool {
        flow.state.lock().unwrap().closed
    }

    #[test]
    fn a_receiver_that_keeps_acknowledging_is_waited_for_past_the_stall_limit() {
        let flow = Arc::new(Flow::new());
        flow.sent(10_000);
        let (done, drained) = mpsc::channel();
        let helper = Arc::clone(&flow);
        // Acknowledges a little every 100 ms for over a second: four times the stall limit in all, never silent for it.
        let thread = std::thread::spawn(move || {
            for _ in 0..12 {
                std::thread::sleep(Duration::from_millis(100));
                helper.ack(1);
            }
            done.send(()).unwrap();
        });
        let started = Instant::now();
        wait_for_drain(&drained, &flow, STALL);
        thread.join().unwrap();
        assert!(started.elapsed() >= Duration::from_millis(1100), "gave up after {:?}, with the receiver still acknowledging", started.elapsed());
        assert!(!closed(&flow), "the flow was closed under a receiver that was still acknowledging");
    }

    #[test]
    fn a_receiver_that_keeps_receiving_counts_as_moving_too() {
        // Output still being sent to it is movement even when nothing has been acknowledged yet.
        let flow = Arc::new(Flow::new());
        let (done, drained) = mpsc::channel();
        let helper = Arc::clone(&flow);
        let thread = std::thread::spawn(move || {
            for _ in 0..12 {
                std::thread::sleep(Duration::from_millis(100));
                helper.sent(1);
            }
            done.send(()).unwrap();
        });
        wait_for_drain(&drained, &flow, STALL);
        thread.join().unwrap();
        assert!(!closed(&flow));
    }

    /// Runs the wait on another thread and fails the test, instead of hanging the suite, if it does not end in time: a
    /// wait that never gives up is the very mistake these tests exist to catch. Returns how long the wait took.
    fn wait_within(limit: Duration, drained: mpsc::Receiver<()>, flow: Arc<Flow>, stall: Duration) -> Duration {
        let (finished, result) = mpsc::channel();
        std::thread::spawn(move || {
            let started = Instant::now();
            wait_for_drain(&drained, &flow, stall);
            let _ = finished.send(started.elapsed());
        });
        result.recv_timeout(limit).unwrap_or_else(|_| panic!("the wait for the reader to drain did not end within {limit:?}: it never gives up on a receiver that has gone quiet"))
    }

    #[test]
    fn a_receiver_that_goes_quiet_is_given_up_on_and_the_flow_is_closed_so_the_reader_ends() {
        let flow = Arc::new(Flow::new());
        flow.sent(10_000);
        let (_keep_open, drained) = mpsc::channel::<()>();
        let waited = wait_within(Duration::from_secs(5), drained, Arc::clone(&flow), STALL);
        assert!(waited >= STALL && waited < STALL * 8, "waited {waited:?}");
        assert!(closed(&flow), "a quiet receiver was given up on but the flow stayed open, so a paused reader would wait for ever");
        assert!(!flow.wait_for_room(), "a reader waiting for room must be told the session is over");
    }

    #[test]
    fn a_receiver_that_acknowledges_for_a_while_and_then_goes_quiet_is_given_up_on_too() {
        // Movement resets the clock; it does not switch the limit off. Two acknowledgements, then nothing.
        let flow = Arc::new(Flow::new());
        flow.sent(10_000);
        let (_keep_open, drained) = mpsc::channel::<()>();
        let helper = Arc::clone(&flow);
        std::thread::spawn(move || {
            for _ in 0..2 {
                std::thread::sleep(Duration::from_millis(100));
                helper.ack(1);
            }
        });
        let waited = wait_within(Duration::from_secs(5), drained, Arc::clone(&flow), STALL);
        assert!(waited >= STALL + Duration::from_millis(150), "gave up after {waited:?}, before the receiver had been quiet for the limit");
        assert!(closed(&flow), "a receiver that stopped after moving was never given up on");
    }

    #[test]
    fn a_reader_that_has_finished_ends_the_wait_at_once_and_leaves_the_flow_open() {
        let flow = Flow::new();
        let (done, drained) = mpsc::channel();
        done.send(()).unwrap();
        let started = Instant::now();
        wait_for_drain(&drained, &flow, Duration::from_secs(30));
        assert!(started.elapsed() < Duration::from_secs(5));
        assert!(!closed(&flow));
    }
}
