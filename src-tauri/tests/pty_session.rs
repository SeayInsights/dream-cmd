// Tests of the Rust-owned PTY session (ADR 0006). They drive the session manager directly, with no
// Tauri and no webview, so the same code is exercised that the commands later call. They run against
// the real operating system PTY: ConPTY on Windows, a pseudo-terminal on Linux and macOS.
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use dream_command_lib::pty::session::{
    default_shell_spec, PtyError, PtyEvent, PtyManager, Sink, SpawnSpec, HIGH_WATER_BYTES, MAX_SESSIONS, READ_CHUNK_BYTES,
};

// How long a test waits for something that should happen. Generous on purpose: a busy machine makes a
// pseudo-terminal several times slower, and a limit only needs to separate "slow" from "never".
const WAIT: Duration = Duration::from_secs(60);

/// Collects every event a session emits, in order, and lets a test wait for a condition on them.
struct Collector {
    events: Mutex<Vec<PtyEvent>>,
    changed: Condvar,
    sessions_at_exit: Mutex<Option<usize>>,
}

impl Collector {
    fn new() -> Arc<Self> {
        Arc::new(Self { events: Mutex::new(Vec::new()), changed: Condvar::new(), sessions_at_exit: Mutex::new(None) })
    }

    fn sink(self: &Arc<Self>) -> Sink {
        let me = Arc::clone(self);
        Arc::new(move |event| {
            me.events.lock().unwrap().push(event);
            me.changed.notify_all();
        })
    }

    fn wait_for(&self, what: &str, condition: impl Fn(&[PtyEvent]) -> bool) {
        self.wait_for_within(WAIT, what, condition);
    }

    fn wait_for_within(&self, limit: Duration, what: &str, condition: impl Fn(&[PtyEvent]) -> bool) {
        let deadline = Instant::now() + limit;
        let mut events = self.events.lock().unwrap();
        while !condition(&events) {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                panic!("timed out waiting for {what}; output so far: {:?}", output_of(&events));
            }
            events = self.changed.wait_timeout(events, left).unwrap().0;
        }
    }

    fn output(&self) -> String {
        output_of(&self.events.lock().unwrap())
    }

    fn output_len(&self) -> usize {
        self.events.lock().unwrap().iter().map(|e| if let PtyEvent::Output(b) = e { b.len() } else { 0 }).sum()
    }

    fn exit(&self) -> Option<Option<i32>> {
        self.events.lock().unwrap().iter().find_map(|e| if let PtyEvent::Exit { code } = e { Some(*code) } else { None })
    }

    /// How many sessions the manager held at the moment the exit event arrived.
    fn sessions_at_exit(&self) -> Option<usize> {
        *self.sessions_at_exit.lock().unwrap()
    }

    fn snapshot(&self) -> Vec<PtyEvent> {
        self.events.lock().unwrap().clone()
    }
}

fn output_of(events: &[PtyEvent]) -> String {
    let mut bytes = Vec::new();
    for event in events {
        if let PtyEvent::Output(chunk) = event {
            bytes.extend_from_slice(chunk);
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

fn has_exit(events: &[PtyEvent]) -> bool {
    events.iter().any(|e| matches!(e, PtyEvent::Exit { .. }))
}


/// Starts a session and answers the way a terminal emulator does, because the program on the other end
/// expects one. On current Windows, ConPTY asks the terminal for its cursor position (ESC [ 6 n) as it
/// starts and waits for the reply before the shell runs; xterm.js answers it in the real app, and these
/// tests have no emulator, so the sink answers instead.
fn spawn_with_terminal(m: &Arc<PtyManager>, spec: SpawnSpec, c: &Arc<Collector>) -> Result<u32, PtyError> {
    spawn_owned_with_terminal(m, "", spec, c)
}

fn spawn_owned_with_terminal(m: &Arc<PtyManager>, owner: &str, spec: SpawnSpec, c: &Arc<Collector>) -> Result<u32, PtyError> {
    let id_cell: Arc<Mutex<Option<u32>>> = Arc::new(Mutex::new(None));
    let record = c.sink();
    let recorder = Arc::clone(c);
    let manager = Arc::clone(m);
    let cell = Arc::clone(&id_cell);
    let sink: Sink = Arc::new(move |event| {
        if let PtyEvent::Output(bytes) = &event {
            if bytes.windows(4).any(|w| w == b"[6n") {
                let deadline = Instant::now() + Duration::from_secs(5);
                loop {
                    if let Some(id) = *cell.lock().unwrap() {
                        let _ = manager.write(id, b"[1;1R");
                        break;
                    }
                    if Instant::now() > deadline {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
        }
        if matches!(event, PtyEvent::Exit { .. }) {
            // Read before the event is recorded, so a test that wakes on the exit sees the count from that moment.
            *recorder.sessions_at_exit.lock().unwrap() = Some(manager.count());
        }
        record(event);
    });
    let id = m.spawn_owned(owner, spec, sink)?;
    *id_cell.lock().unwrap() = Some(id);
    Ok(id)
}

fn spec(program: &str, args: &[&str]) -> SpawnSpec {
    SpawnSpec { program: program.into(), args: args.iter().map(|a| a.to_string()).collect(), cwd: None, rows: 24, cols: 80 }
}

// One command per operating system, so every test means the same thing everywhere.
fn run_command(unix: &str, windows: &str) -> SpawnSpec {
    if cfg!(windows) {
        spec("cmd.exe", &["/c", windows])
    } else {
        spec("/bin/sh", &["-c", unix])
    }
}

fn interactive_shell() -> SpawnSpec {
    if cfg!(windows) { spec("cmd.exe", &[]) } else { spec("/bin/sh", &[]) }
}

fn long_running() -> SpawnSpec {
    run_command("sleep 120", "ping -n 120 127.0.0.1 > nul")
}

/// The flood tests move megabytes through a pseudo-terminal one at a time; run side by side they slow each
/// other and the rest of the suite enough to make timing-based checks unreliable.
static HEAVY: Mutex<()> = Mutex::new(());

fn heavy() -> std::sync::MutexGuard<'static, ()> {
    HEAVY.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// A file well beyond the high-water mark, printed by the platform's own tool, so the flood is fast and
/// finite on every platform. Deleted when dropped.
struct FloodFile(PathBuf);

impl FloodFile {
    /// Well past the high-water mark: enough for the reader to pause and for the gate to be tested.
    const LARGE: usize = 3 * 1024 * 1024;
    /// Past it, but quick to deliver at ConPTY's speed.
    const SMALL: usize = 3 * 512 * 1024;

    /// One line of the flood, with its line feed.
    const LINE: &'static str = "flood-line-of-text-to-fill-the-pipe-0123456789
";

    fn new(tag: &str, bytes: usize) -> Self {
        let path = std::env::temp_dir().join(format!("pty-flood-{}-{tag}.txt", std::process::id()));
        std::fs::write(&path, Self::LINE.repeat(bytes / Self::LINE.len())).unwrap();
        Self(path)
    }

    fn print(&self) -> SpawnSpec {
        let path = self.0.to_string_lossy().into_owned();
        if cfg!(windows) { spec("cmd.exe", &["/c", "type", &path]) } else { spec("/bin/cat", &[&path]) }
    }
}

impl FloodFile {
    /// Prints the file in writes of 4 KiB, so that whatever the reader has not taken yet is a few small writes that the
    /// pseudo-terminal's buffer can hold: the program can finish, and exit, while the reader is paused. (`cat` writes
    /// 128 KiB at a time, and its last block stays blocked until the reader takes most of it.)
    fn print_in_small_writes(&self) -> SpawnSpec {
        let path = self.0.to_string_lossy().into_owned();
        if cfg!(windows) { spec("cmd.exe", &["/c", "type", &path]) } else { spec("/bin/sh", &["-c", &format!("dd if='{path}' bs=4096 2>/dev/null")]) }
    }
}

impl FloodFile {
    /// Like `print_in_small_writes`, and the program creates `marker` once its last write has returned. A marker that
    /// exists while the reader is paused therefore means the program finished with its tail still in the pseudo-terminal.
    fn print_in_small_writes_then_mark(&self, marker: &std::path::Path) -> SpawnSpec {
        let path = self.0.to_string_lossy().into_owned();
        if cfg!(windows) {
            spec("cmd.exe", &["/c", "type", &path])
        } else {
            spec("/bin/sh", &["-c", &format!("dd if='{path}' bs=4096 2>/dev/null; touch '{}'", marker.display())])
        }
    }
}

impl Drop for FloodFile {
    fn drop(&mut self) {
        std::fs::remove_file(&self.0).ok();
    }
}

// Typing into a shell: the resulting text is built so it can only appear if the command RAN, not
// from the terminal echoing what was typed ('mar''ker' and mar^ker both print "marker").
fn type_marker(token: &str) -> String {
    if cfg!(windows) { format!("echo mar^ker-{token}\r") } else { format!("echo mar''ker-{token}\r") }
}

fn wait_for_exit(c: &Collector) {
    c.wait_for("the session to report its exit", has_exit);
}

fn wait_until_no_sessions(m: &PtyManager) {
    let deadline = Instant::now() + WAIT;
    while m.count() > 0 {
        assert!(Instant::now() < deadline, "sessions still open: {}", m.count());
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn output_of_a_command_reaches_the_sink_and_the_exit_comes_last() {
    let m = Arc::new(PtyManager::new());
    let c = Collector::new();
    spawn_with_terminal(&m, run_command("echo hello-from-pty", "echo hello-from-pty"), &c).expect("spawn");
    wait_for_exit(&c);
    assert!(c.output().contains("hello-from-pty"), "output was {:?}", c.output());
    assert_eq!(c.exit(), Some(Some(0)));
    assert_eq!(c.sessions_at_exit(), Some(0), "the session must be gone from the manager before its exit is reported");
    let events = c.snapshot();
    assert!(matches!(events.last(), Some(PtyEvent::Exit { .. })), "the exit must be the last event: {events:?}");
    assert_eq!(events.iter().filter(|e| matches!(e, PtyEvent::Exit { .. })).count(), 1, "exactly one exit event");
}

#[test]
fn the_exit_code_of_the_program_is_reported() {
    let m = Arc::new(PtyManager::new());
    let c = Collector::new();
    spawn_with_terminal(&m, run_command("exit 7", "exit 7"), &c).expect("spawn");
    wait_for_exit(&c);
    assert_eq!(c.exit(), Some(Some(7)));
}

#[test]
fn input_written_to_a_shell_reaches_it_and_the_command_runs() {
    let m = Arc::new(PtyManager::new());
    let c = Collector::new();
    let id = spawn_with_terminal(&m, interactive_shell(), &c).expect("spawn");
    m.write(id, type_marker("a1").as_bytes()).expect("write");
    c.wait_for("the command typed into the shell to have run", |e| output_of(e).contains("marker-a1"));
    m.write(id, b"exit 3\r").expect("write exit");
    wait_for_exit(&c);
    assert_eq!(c.exit(), Some(Some(3)));
}

#[test]
fn a_resize_changes_the_size_the_program_sees() {
    let m = Arc::new(PtyManager::new());
    let c = Collector::new();
    let id = spawn_with_terminal(&m, interactive_shell(), &c).expect("spawn");
    let ask = if cfg!(windows) { "mode con\r" } else { "stty size\r" };

    m.write(id, ask.as_bytes()).unwrap();
    c.wait_for("the first size report", |e| {
        let out = output_of(e);
        out.contains("24") && out.contains("80")
    });
    let before = c.output().len();

    m.resize(id, 41, 117).expect("resize");
    m.write(id, ask.as_bytes()).unwrap();
    c.wait_for("the size report after the resize", |e| {
        let out = output_of(e);
        let after = &out[before.min(out.len())..];
        after.contains("41") && after.contains("117")
    });
    m.kill(id).ok();
}

#[test]
fn kill_ends_a_running_program_and_removes_the_session() {
    let m = Arc::new(PtyManager::new());
    let c = Collector::new();
    let id = spawn_with_terminal(&m, long_running(), &c).expect("spawn");
    assert_eq!(m.count(), 1);
    m.kill(id).expect("kill");
    wait_for_exit(&c);
    wait_until_no_sessions(&m);
    assert!(matches!(m.write(id, b"x"), Err(PtyError::UnknownSession(_))), "a killed session cannot be written to");
}

#[test]
fn an_unknown_session_is_an_error_for_every_operation() {
    let m = Arc::new(PtyManager::new());
    assert!(matches!(m.write(4242, b"x"), Err(PtyError::UnknownSession(4242))));
    assert!(matches!(m.resize(4242, 24, 80), Err(PtyError::UnknownSession(4242))));
    assert!(matches!(m.kill(4242), Err(PtyError::UnknownSession(4242))));
    assert!(matches!(m.ack(4242, 10), Err(PtyError::UnknownSession(4242))));
}

#[test]
fn sessions_are_capped_and_a_freed_slot_can_be_used_again() {
    let m = Arc::new(PtyManager::new());
    let mut ids = Vec::new();
    let collectors: Vec<_> = (0..MAX_SESSIONS).map(|_| Collector::new()).collect();
    for c in &collectors {
        ids.push(spawn_with_terminal(&m, long_running(), c).expect("spawn within the cap"));
    }
    assert_eq!(m.count(), MAX_SESSIONS);
    let extra = Collector::new();
    assert!(matches!(spawn_with_terminal(&m, long_running(), &extra), Err(PtyError::TooManySessions(n)) if n == MAX_SESSIONS));
    assert_eq!(m.count(), MAX_SESSIONS, "a refused spawn must not leave a session behind");

    m.kill(ids[0]).unwrap();
    collectors[0].wait_for("the killed session to exit", has_exit);
    wait_until_no_sessions_below(&m, MAX_SESSIONS);
    let again = Collector::new();
    let id = spawn_with_terminal(&m, long_running(), &again).expect("a freed slot can be used");
    m.kill(id).ok();
    m.kill_all();
    wait_until_no_sessions(&m);
}

fn wait_until_no_sessions_below(m: &PtyManager, limit: usize) {
    let deadline = Instant::now() + WAIT;
    while m.count() >= limit {
        assert!(Instant::now() < deadline, "no slot freed");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn kill_all_ends_every_session() {
    let m = Arc::new(PtyManager::new());
    let collectors: Vec<_> = (0..3).map(|_| Collector::new()).collect();
    for c in &collectors {
        spawn_with_terminal(&m, long_running(), c).unwrap();
    }
    m.kill_all();
    for c in &collectors {
        c.wait_for("every session to exit", has_exit);
    }
    wait_until_no_sessions(&m);
}

#[test]
fn a_size_of_zero_or_an_absurd_size_is_refused_before_anything_starts() {
    let m = Arc::new(PtyManager::new());
    for (rows, cols) in [(0, 80), (24, 0), (0, 0), (5000, 80), (24, 5000)] {
        let c = Collector::new();
        let mut s = long_running();
        s.rows = rows;
        s.cols = cols;
        assert!(matches!(spawn_with_terminal(&m, s, &c), Err(PtyError::InvalidSize { .. })), "{rows}x{cols}");
    }
    assert_eq!(m.count(), 0);
    let c = Collector::new();
    let id = spawn_with_terminal(&m, long_running(), &c).unwrap();
    for (rows, cols) in [(0, 80), (24, 0), (5000, 80)] {
        assert!(matches!(m.resize(id, rows, cols), Err(PtyError::InvalidSize { .. })), "{rows}x{cols}");
    }
    m.kill(id).ok();
}

#[test]
fn a_missing_program_or_directory_is_an_error_and_leaves_no_session() {
    let m = Arc::new(PtyManager::new());
    let c = Collector::new();
    let err = spawn_with_terminal(&m, spec("definitely-not-a-program-7f3a9", &[]), &c);
    assert!(matches!(err, Err(PtyError::Spawn(_))), "{err:?}");
    let mut in_missing_dir = long_running();
    in_missing_dir.cwd = Some(PathBuf::from("this-directory-does-not-exist-7f3a9"));
    assert!(matches!(spawn_with_terminal(&m, in_missing_dir, &c), Err(PtyError::Spawn(_))));
    assert_eq!(m.count(), 0);
    assert!(c.snapshot().is_empty(), "no event for a session that never started");
}

#[test]
fn the_working_directory_is_honoured() {
    let dir = std::env::temp_dir().join(format!("pty-cwd-test-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let m = Arc::new(PtyManager::new());
    let c = Collector::new();
    let mut s = run_command("pwd", "cd");
    s.cwd = Some(dir.clone());
    spawn_with_terminal(&m, s, &c).unwrap();
    wait_for_exit(&c);
    let name = dir.file_name().unwrap().to_string_lossy().into_owned();
    assert!(c.output().contains(&name), "expected {name} in {:?}", c.output());
    std::fs::remove_dir_all(&dir).ok();
}

/// Waits until output has reached the high-water mark and then stopped changing, and returns how much
/// arrived. ConPTY and a shell deliver at their own speed, so this waits for the pause instead of guessing a time.
fn wait_until_paused(c: &Collector) -> usize {
    // A megabyte through ConPTY takes about two seconds on a quiet machine and over a minute on one whose
    // processors are all busy; this limit only separates "slow" from "never".
    let deadline = Instant::now() + Duration::from_secs(240);
    let mut last = c.output_len();
    let mut stable_since = Instant::now();
    loop {
        std::thread::sleep(Duration::from_millis(100));
        let now = c.output_len();
        if now != last {
            last = now;
            stable_since = Instant::now();
        } else if now >= HIGH_WATER_BYTES && stable_since.elapsed() >= Duration::from_millis(800) {
            return now;
        }
        assert!(Instant::now() < deadline, "output never paused: {now} bytes (the mark is {HIGH_WATER_BYTES})");
    }
}

#[test]
fn output_pauses_when_the_receiver_falls_behind_and_resumes_when_it_catches_up() {
    let m = Arc::new(PtyManager::new());
    let c = Collector::new();
    let _turn = heavy();
    let flood = FloodFile::new("pause", FloodFile::LARGE);
    let id = spawn_with_terminal(&m, flood.print(), &c).expect("spawn");

    let stalled = wait_until_paused(&c);
    // Without acknowledgements the reader stops once the high-water mark plus a read or two is unread.
    assert!(stalled <= HIGH_WATER_BYTES + 2 * READ_CHUNK_BYTES, "received {stalled} bytes with nothing acknowledged");
    std::thread::sleep(Duration::from_millis(700));
    assert_eq!(c.output_len(), stalled, "output must stay paused while nothing is acknowledged");

    m.ack(id, stalled).expect("ack");
    c.wait_for("output to resume after the acknowledgement", |e| {
        e.iter().map(|x| if let PtyEvent::Output(b) = x { b.len() } else { 0 }).sum::<usize>() > stalled
    });
    m.kill(id).ok();
    // A killed session that is paused must still end: the reader may not wait forever for an ack.
    // Promptly: the drain limit (5 s) would end it too, so a kill that does not release the reader is caught.
    c.wait_for_within(Duration::from_millis(1500), "the paused session to exit promptly after kill", has_exit);
}

/// A flood that is a few kilobytes more than the high-water mark once the terminal has turned each line feed into a
/// carriage return and a line feed, followed by one short last line a test can look for. The reader pauses a read or
/// two past the mark, so what is left unread is a few kilobytes: small enough for the pseudo-terminal's own buffer
/// (about 16 KiB on Linux), so a program that prints it in small writes can finish, and exit, while the reader is
/// paused. A flood of exactly the mark leaves 20 KB or more, which the buffer cannot hold.
fn flood_with_a_short_last_line(tag: &str, last_line: &str) -> FloodFile {
    use std::io::Write;
    let printed_line = FloodFile::LINE.len() + 1; // the line and the carriage return the terminal adds
    let lines = (HIGH_WATER_BYTES + 8 * 1024) / printed_line;
    let flood = FloodFile::new(tag, lines * FloodFile::LINE.len());
    let mut file = std::fs::OpenOptions::new().append(true).open(&flood.0).unwrap();
    file.write_all(format!("{last_line}
").as_bytes()).unwrap();
    drop(file);
    flood
}

/// A flood that brings the reader to the high-water mark with one last line written after a wait, so the reader has
/// taken everything before it when it arrives, and that last write is the one that crosses the mark: the reader pauses
/// with nothing left unread. That is the only way to have a program that finished while the reader is paused on every
/// platform: a macOS pseudo-terminal does not let a program that has unread output finish exiting (measured on CI,
/// Dream Studio 3ac3a129: 16 unread bytes are enough, 0 are not), while on Linux it does. The size cannot be made exact
/// on macOS: under backpressure it adds a few carriage returns of its own (1 to 9 in 40 runs), which only push the
/// total past the mark, so the bulk stops about 100 bytes short of it and the last line crosses it.
#[cfg(unix)]
struct FloodThenLastLine {
    flood: FloodFile,
    last_line: String,
}

#[cfg(unix)]
impl FloodThenLastLine {
    fn new(tag: &str) -> Self {
        let printed_line = FloodFile::LINE.len() + 1; // the line and the carriage return the terminal adds
        // 110 characters: the printed last line (with its carriage return and line feed) is then 112 bytes, and what is
        // left of the mark divides into whole lines.
        let last_line = format!("the-last-line-{}", "-".repeat(96));
        let printed_last = last_line.len() + 2;
        let lines = (HIGH_WATER_BYTES - printed_last) / printed_line;
        assert_eq!(lines * printed_line + printed_last, HIGH_WATER_BYTES, "the last line must be sized to fill the mark exactly");
        Self { flood: FloodFile::new(tag, lines * FloodFile::LINE.len()), last_line }
    }

    /// The bulk in writes of 4 KiB, then a wait for the reader to take it, then the last line in one write.
    fn spec(&self) -> SpawnSpec {
        let path = self.flood.0.to_string_lossy().into_owned();
        let script = format!("dd if='{path}' bs=4096 2>/dev/null; sleep 3; printf '%s\\n' '{}'", self.last_line);
        spec("/bin/sh", &["-c", &script])
    }
}

/// A program that ends on its own while the receiver is a megabyte behind, then a receiver that catches up. Returns
/// whether the program had finished its last write while the reader was still paused (its tail left in the
/// pseudo-terminal), which a Linux pseudo-terminal allows and a macOS one or ConPTY does not: there the program is still
/// blocked, and the receiver's acknowledgements are what let it finish (Dream Studio 3ac3a129, b9cb5cd4).
fn natural_exit_while_paused(tag: &str) -> bool {
    let m = Arc::new(PtyManager::new());
    let c = Collector::new();
    let _turn = heavy();
    let flood = flood_with_a_short_last_line(tag, "the-very-last-line-end-of-flood");
    let marker = std::env::temp_dir().join(format!("pty-finished-{}-{tag}", std::process::id()));
    std::fs::remove_file(&marker).ok();
    let id = spawn_with_terminal(&m, flood.print_in_small_writes_then_mark(&marker), &c).expect("spawn");
    let stalled = wait_until_paused(&c);
    assert!(!c.output().contains("end-of-flood"), "the last line arrived before the pause: the test would prove nothing");
    // Time for the program to finish and its end to be noticed, with the reader still paused and nothing acknowledged.
    std::thread::sleep(Duration::from_millis(1500));
    let finished_while_paused = marker.exists();
    let mut acked = 0;
    let deadline = Instant::now() + Duration::from_secs(240);
    while c.exit().is_none() {
        let have = c.output_len();
        if have > acked {
            // The session may already be gone from the manager; what matters is that the output arrives.
            m.ack(id, have - acked).ok();
            acked = have;
        }
        assert!(Instant::now() < deadline, "no exit: {acked} bytes acknowledged, {stalled} at the pause");
        std::thread::sleep(Duration::from_millis(20));
    }
    std::fs::remove_file(&marker).ok();
    assert!(c.output().contains("the-very-last-line-end-of-flood"), "the tail was dropped: {} bytes arrived, the pause was at {stalled}", c.output_len());
    assert_eq!(c.exit(), Some(Some(0)));
    finished_while_paused
}

/// Every platform: a receiver that is a megabyte behind and then catches up gets the whole output, tail included, and
/// then the exit. Whether the program had already finished while the reader was paused is the next test's claim, and
/// holds on Linux only.
#[test]
fn a_receiver_that_catches_up_after_a_pause_gets_the_whole_output_and_then_the_exit() {
    natural_exit_while_paused("catchup");
}

/// Linux only. On macOS a program with unread output does not finish exiting (measured on CI, Dream Studio 3ac3a129),
/// so the case "the program ended while the reader was paused" cannot happen there: the test is listed as ignored, so
/// the CI log says it was not run. ConPTY keeps the program blocked on its write the same way, so it is left out there.
/// The session may not be taken out of reach of the acknowledgements when the program has ended, which would leave the
/// reader paused until the drain timeout dropped the tail.
#[cfg_attr(target_os = "macos", ignore = "a macOS pseudo-terminal does not let a program with unread output finish exiting (Dream Studio 3ac3a129)")]
#[cfg(unix)]
#[test]
fn a_program_that_ended_while_the_reader_was_paused_still_has_its_tail_delivered() {
    assert!(
        natural_exit_while_paused("endedpaused"),
        "the program had not finished its last write while the reader was paused: this test would prove nothing"
    );
}

// Unix only: a program that ends on its own while the reader is paused needs the pseudo-terminal to hold its last
// output, which ConPTY does not promise (there the program stays blocked on its write until the receiver reads).
// The last line crosses the mark after the reader has taken the rest, so nothing is left unread when it pauses: a program
// with unread output does not finish exiting on macOS, and with 8 KiB left this test timed out on every macOS run and on
// Ubuntu once (Dream Studio 3ac3a129).
#[cfg(unix)]
#[test]
fn natural_exit_with_a_receiver_that_never_acknowledges_still_ends_the_session() {
    let m = Arc::new(PtyManager::new());
    let c = Collector::new();
    let _turn = heavy();
    let flood = FloodThenLastLine::new("neverack");
    spawn_with_terminal(&m, flood.spec(), &c).expect("spawn");
    let paused = wait_until_paused(&c);
    // Everything, the last line too, was read before the pause. If not, a program with unread output may never finish
    // exiting (macOS) and this would only show as a 60 s timeout.
    assert!(c.output().contains(&flood.last_line), "the last line had not arrived at the pause ({paused} bytes): something is left unread");
    // Nothing is acknowledged, so nothing moves: the session gives up on the rest after the drain limit (5 s), ends,
    // and is released, instead of waiting for a receiver that is not there.
    c.wait_for("a session whose receiver never acknowledges to end", has_exit);
    wait_until_no_sessions(&m);
    // The reader that was paused waiting for the receiver is ended too, not left waiting: it holds a clone of the
    // sink, which holds the collector, so while it lives the collector cannot be freed.
    let weak = Arc::downgrade(&c);
    drop(c);
    let deadline = Instant::now() + Duration::from_secs(10);
    while weak.upgrade().is_some() {
        assert!(Instant::now() < deadline, "the reader thread of a given-up session is still alive, waiting for room");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn a_receiver_that_keeps_up_gets_the_whole_output() {
    let m = Arc::new(PtyManager::new());
    let c = Collector::new();
    let _turn = heavy();
    let flood = FloodFile::new("whole", FloodFile::SMALL);
    let id = spawn_with_terminal(&m, flood.print(), &c).expect("spawn");
    let mut acked = 0;
    let deadline = Instant::now() + Duration::from_secs(240);
    while c.exit().is_none() {
        let have = c.output_len();
        if have > acked {
            m.ack(id, have - acked).ok();
            acked = have;
        }
        assert!(Instant::now() < deadline, "the flood never finished: {acked} bytes");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(c.output_len() >= FloodFile::SMALL, "only {} of {} bytes arrived", c.output_len(), FloodFile::SMALL);
}

#[test]
fn acknowledging_more_than_was_sent_does_not_break_the_flow_control() {
    let m = Arc::new(PtyManager::new());
    let c = Collector::new();
    let _turn = heavy();
    let flood = FloodFile::new("overack", FloodFile::LARGE);
    let id = spawn_with_terminal(&m, flood.print(), &c).unwrap();
    let first = wait_until_paused(&c);
    m.ack(id, usize::MAX).expect("an over-acknowledgement is tolerated");
    c.wait_for("output to move on after the acknowledgement", |e| {
        e.iter().map(|x| if let PtyEvent::Output(b) = x { b.len() } else { 0 }).sum::<usize>() > first
    });
    let second = wait_until_paused(&c);
    // If the over-acknowledgement had opened the gate for good, the flood would run on to the end of the file.
    assert!(second <= first + HIGH_WATER_BYTES + 2 * READ_CHUNK_BYTES, "{first} then {second}");
    assert!(second < FloodFile::LARGE, "the whole file arrived: the gate stayed open");
    m.kill(id).ok();
}

#[test]
fn the_default_shell_starts_takes_input_and_exits() {
    let m = Arc::new(PtyManager::new());
    let c = Collector::new();
    let id = spawn_with_terminal(&m, default_shell_spec(None, 24, 80), &c).expect("the default shell must start");
    let line = if cfg!(windows) { "Write-Output (\"mar\"+\"ker-d1\")\r" } else { "echo mar''ker-d1\r" };
    m.write(id, line.as_bytes()).unwrap();
    c.wait_for("the default shell to run a command", |e| output_of(e).contains("marker-d1"));
    m.write(id, b"exit\r").unwrap();
    wait_for_exit(&c);
    assert_eq!(c.exit(), Some(Some(0)));
}

// ---- the process tree ---------------------------------------------------------------------------------

fn unique_wait(count: u32) -> SpawnSpec {
    run_command(&format!("sleep {count}; echo done"), &format!("ping -n {count} 127.0.0.1 > nul"))
}

/// Ids of the program that waits the given number of seconds, which the shell started and which a test
/// marks by an unusual count. Looks at the whole machine, so it finds an orphan whatever its parent was.
fn waiting_programs(count: u32) -> Vec<u32> {
    #[cfg(windows)]
    {
        let script = format!(
            "Get-CimInstance Win32_Process | Where-Object {{ $_.Name -eq 'PING.EXE' -and $_.CommandLine -like '*-n {count} *' }} | ForEach-Object {{ $_.ProcessId }}"
        );
        let out = std::process::Command::new("powershell").args(["-NoProfile", "-Command", &script]).output().expect("powershell");
        String::from_utf8_lossy(&out.stdout).split_whitespace().filter_map(|n| n.parse().ok()).collect()
    }
    #[cfg(target_os = "macos")]
    {
        // there is no /proc: ask `ps` for every process's id and command line
        let out = std::process::Command::new("ps").args(["-axo", "pid=,command="]).output().expect("ps");
        let wanted = count.to_string();
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .filter_map(|line| {
                let (pid, command) = line.trim_start().split_once(char::is_whitespace)?;
                let mut parts = command.split_whitespace();
                let (program, argument) = (parts.next()?, parts.next()?);
                (parts.next().is_none() && program.ends_with("sleep") && argument == wanted).then(|| pid.parse::<u32>().ok()).flatten()
            })
            .collect()
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        let wanted = count.to_string();
        let mut found = Vec::new();
        for entry in std::fs::read_dir("/proc").unwrap().flatten() {
            let Ok(pid) = entry.file_name().to_string_lossy().parse::<u32>() else { continue };
            let Ok(raw) = std::fs::read(entry.path().join("cmdline")) else { continue };
            let parts: Vec<&[u8]> = raw.split(|b| *b == 0).filter(|p| !p.is_empty()).collect();
            if parts.len() == 2 && parts[0].ends_with(b"sleep") && parts[1] == wanted.as_bytes() {
                found.push(pid);
            }
        }
        found
    }
}

fn kill_programs(pids: &[u32]) {
    for pid in pids {
        #[cfg(windows)]
        let _ = std::process::Command::new("taskkill").args(["/PID", &pid.to_string(), "/F"]).output();
        #[cfg(not(windows))]
        let _ = std::process::Command::new("kill").args(["-9", &pid.to_string()]).output();
    }
}

/// Waits until a program with this count is present (or absent), and cleans up after itself if it times out.
fn wait_for_programs(count: u32, present: bool, what: &str) {
    wait_for_programs_within(WAIT, count, present, what);
}

fn wait_for_programs_within(limit: Duration, count: u32, present: bool, what: &str) {
    let deadline = Instant::now() + limit;
    loop {
        let found = waiting_programs(count);
        if found.is_empty() != present {
            return;
        }
        if Instant::now() > deadline {
            kill_programs(&found);
            panic!("{what}: programs {found:?} (waiting {count}s)");
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

#[test]
fn killing_a_session_also_ends_the_programs_the_shell_started() {
    let m = Arc::new(PtyManager::new());
    let c = Collector::new();
    let id = spawn_with_terminal(&m, unique_wait(117), &c).expect("spawn");
    wait_for_programs(117, true, "the program the shell starts never appeared");
    m.kill(id).expect("kill");
    wait_for_exit(&c);
    // Promptly: the job also ends them when the session is finally dropped, a few seconds later, so waiting
    // longer would pass without the kill ending the tree.
    wait_for_programs_within(Duration::from_millis(2000), 117, false, "the program the shell started is still running after the session was killed");
}

// A program the user started detached from the terminal (in its own console on Windows) is theirs: it must
// survive the shell ending on its own. A console program that shares the terminal ends with it, as it
// would when a console window is closed (on Unix it gets SIGHUP when the terminal closes); that is the
// operating system's rule and is not tested here. `setsid` is the Unix counterpart of `start`: its own session.
// Not on macOS: it has no `setsid` command, so the shell here cannot start the detached program it is meant to leave behind.
#[cfg_attr(target_os = "macos", ignore = "macOS has no setsid command")]
#[test]
fn a_program_started_detached_outlives_a_shell_that_ended_on_its_own() {
    let m = Arc::new(PtyManager::new());
    let c = Collector::new();
    let leave = run_command(
        // Give the forked child time to leave the terminal's session before this shell ends; a shell that
        // exits first hangs up on a child that has not yet left.
        "setsid -f sleep 118 </dev/null >/dev/null 2>&1; sleep 0.3; echo started",
        "start /min ping -n 118 127.0.0.1 > nul & echo started",
    );
    spawn_with_terminal(&m, leave, &c).expect("spawn");
    wait_for_exit(&c);
    assert_eq!(c.exit(), Some(Some(0)));
    std::thread::sleep(Duration::from_millis(1500));
    let still_there = waiting_programs(118);
    kill_programs(&still_there);
    assert!(!still_there.is_empty(), "a shell that ended by itself must not take down what it left running");
}

// ---- review round 2: honest reports, ownership, and what only a precise test can tell -------------------

// A program ended by a signal has no exit code. The pseudo-terminal library fills one in (1), and showing that
// would claim the program chose it.
#[cfg(unix)]
#[test]
fn a_program_ended_by_a_signal_is_reported_with_no_exit_code() {
    let m = Arc::new(PtyManager::new());
    let c = Collector::new();
    spawn_with_terminal(&m, run_command("kill -9 $$", ""), &c).expect("spawn");
    wait_for_exit(&c);
    assert_eq!(c.exit(), Some(None), "a signal death must not be given an exit code");
}

#[test]
fn a_working_directory_that_is_a_file_is_not_called_missing() {
    let file = std::env::temp_dir().join(format!("pty-cwd-file-{}.txt", std::process::id()));
    std::fs::write(&file, "not a directory").unwrap();
    let m = Arc::new(PtyManager::new());
    let c = Collector::new();
    let mut in_a_file = long_running();
    in_a_file.cwd = Some(file.clone());
    let message = match spawn_with_terminal(&m, in_a_file, &c) {
        Err(error @ PtyError::Spawn(_)) => error.to_string(),
        other => panic!("expected a spawn error, got {other:?}"),
    };
    let mut missing = long_running();
    missing.cwd = Some(PathBuf::from("this-directory-does-not-exist-7f3a9"));
    let missing_message = spawn_with_terminal(&m, missing, &c).unwrap_err().to_string();
    std::fs::remove_file(&file).ok();
    assert!(message.contains("is not a directory"), "{message}");
    assert!(!message.contains("does not exist"), "{message}");
    assert!(missing_message.contains("does not exist"), "{missing_message}");
    assert_eq!(m.count(), 0);
}

#[test]
fn ending_a_pages_terminals_leaves_other_pages_alone() {
    let m = Arc::new(PtyManager::new());
    let (first, second, other) = (Collector::new(), Collector::new(), Collector::new());
    spawn_owned_with_terminal(&m, "page-1", long_running(), &first).expect("spawn");
    spawn_owned_with_terminal(&m, "page-1", long_running(), &second).expect("spawn");
    let other_id = spawn_owned_with_terminal(&m, "page-2", long_running(), &other).expect("spawn");

    m.kill_owned_by("nobody");
    assert_eq!(m.count(), 3, "an owner with no sessions ends nothing");

    m.kill_owned_by("page-1");
    first.wait_for("the first of the page's terminals to end", has_exit);
    second.wait_for("the second of the page's terminals to end", has_exit);
    assert_eq!(m.count(), 1, "only the other page's terminal remains");
    assert!(other.exit().is_none(), "the other page's terminal must keep running");
    assert!(m.write(other_id, b"x").is_ok());

    m.kill_owned_by("page-2");
    other.wait_for("the last terminal to end", has_exit);
    assert_eq!(m.count(), 0);
}

// Acknowledging part of what was sent lets only that much more through. A counter that went to zero on any
// acknowledgement would let a whole high-water mark through again and the bound would be gone.
#[test]
fn acknowledging_part_of_the_output_lets_only_that_much_more_through() {
    let m = Arc::new(PtyManager::new());
    let c = Collector::new();
    let _turn = heavy();
    let flood = FloodFile::new("partial", FloodFile::LARGE);
    let id = spawn_with_terminal(&m, flood.print(), &c).expect("spawn");
    let stalled = wait_until_paused(&c);
    let half = stalled / 2;
    m.ack(id, half).expect("ack");
    c.wait_for("output to move on after a partial acknowledgement", |e| {
        e.iter().map(|x| if let PtyEvent::Output(b) = x { b.len() } else { 0 }).sum::<usize>() > stalled
    });
    let second = wait_until_paused(&c);
    // Still unacknowledged after the ack: stalled - half. The reader runs on until that is back at the mark.
    let allowed = stalled + HIGH_WATER_BYTES.saturating_sub(stalled - half) + 2 * READ_CHUNK_BYTES;
    assert!(second <= allowed, "{stalled} then {second} after acknowledging {half}: at most {allowed} may arrive");
    m.kill(id).ok();
}

// A kill must release a reader that is waiting for an acknowledgement. The existing pause test kills after the
// reader has resumed, so it would pass without that; this one kills while the reader is paused.
#[test]
fn a_session_paused_by_flow_control_ends_promptly_when_killed() {
    let m = Arc::new(PtyManager::new());
    let c = Collector::new();
    let _turn = heavy();
    let flood = FloodFile::new("pausedkill", FloodFile::LARGE);
    let id = spawn_with_terminal(&m, flood.print(), &c).expect("spawn");
    wait_until_paused(&c);
    m.kill(id).expect("kill");
    // Promptly: the drain limit (5 s) would end it too, so a kill that leaves the reader waiting is caught.
    c.wait_for_within(Duration::from_millis(1500), "the paused session to exit promptly after kill", has_exit);
}

// A program the shell started in a console of its own is not ended by closing the pseudo-console, so only the
// job object ends it when the session is killed. Without that it would linger until the session is dropped,
// seconds later, which this limit is shorter than.
#[cfg(windows)]
#[test]
fn killing_a_session_ends_a_program_the_shell_started_in_its_own_console() {
    let m = Arc::new(PtyManager::new());
    let c = Collector::new();
    let both = spec("cmd.exe", &["/c", "start /min ping -n 119 127.0.0.1 > nul & ping -n 120 127.0.0.1 > nul"]);
    let id = spawn_with_terminal(&m, both, &c).expect("spawn");
    wait_for_programs(119, true, "the program started in its own console never appeared");
    m.kill(id).expect("kill");
    wait_for_exit(&c);
    wait_for_programs_within(Duration::from_millis(2500), 119, false, "the program in its own console is still running after the session was killed");
}

// TEMPORARY probe 4: with the new flood, how often is the last line missing at the pause?
#[cfg(unix)]
#[test]
fn probe_new_flood_repeats() {
    let mut missing = 0;
    let mut sizes = Vec::new();
    for round in 0..25 {
        let m = Arc::new(PtyManager::new());
        let c = Collector::new();
        let _turn = heavy();
        let flood = FloodThenLastLine::new(&format!("probe{round}"));
        let id = spawn_with_terminal(&m, flood.spec(), &c).expect("spawn");
        let paused = wait_until_paused(&c);
        if !c.output().contains(&flood.last_line) { missing += 1; }
        sizes.push(paused as i64 - HIGH_WATER_BYTES as i64);
        m.kill(id).ok();
    }
    panic!("PROBE4 RESULT on {}: last line missing in {missing} of 25 rounds; paused minus mark: {sizes:?}", std::env::consts::OS);
}
