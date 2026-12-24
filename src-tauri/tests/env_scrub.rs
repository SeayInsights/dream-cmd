// Tests of the environment a terminal child receives (Dream Studio work order dd204719).
//
// A child started by Dream Command inherits Dream Command's own environment. Vendor credentials in it are a
// hazard: in Claude Code's print mode an inherited ANTHROPIC_API_KEY silently switches a session from the
// subscription login to API billing, and an inherited CLAUDE_CODE_OAUTH_TOKEN or CODEX_* variable hands a child
// a credential the approval gate never granted (ADR 0009: never touch vendor logins).
//
// These tests start a real child in a real pseudo-terminal with the credentials set in this process, and read
// back what the child can see. They check behaviour, not a function, so they hold however the scrub is built.
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use dream_command_lib::pty::session::{PtyEvent, PtyManager, Sink, SpawnSpec};

const WAIT: Duration = Duration::from_secs(60);

/// The process environment is shared by every test in this file, and tests run on several threads: one at a
/// time may change it.
static ENV: Mutex<()> = Mutex::new(());

/// Variables set for one test and put back afterwards, even when the test panics.
struct EnvGuard {
    _lock: std::sync::MutexGuard<'static, ()>,
    saved: Vec<(String, Option<String>)>,
}

impl EnvGuard {
    fn set(vars: &[(&str, &str)]) -> Self {
        let lock = ENV.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let mut saved = Vec::new();
        for (name, value) in vars {
            saved.push((name.to_string(), std::env::var(name).ok()));
            std::env::set_var(name, value);
        }
        EnvGuard { _lock: lock, saved }
    }
}

impl Drop for EnvGuard {
    fn drop(&mut self) {
        for (name, old) in self.saved.drain(..) {
            match old {
                Some(value) => std::env::set_var(&name, value),
                None => std::env::remove_var(&name),
            }
        }
    }
}

/// Everything a session emitted, with a wait for its end.
struct Collector {
    events: Mutex<Vec<PtyEvent>>,
    changed: Condvar,
}

impl Collector {
    fn new() -> Arc<Self> {
        Arc::new(Self { events: Mutex::new(Vec::new()), changed: Condvar::new() })
    }

    fn wait_for_exit(&self) -> String {
        let deadline = Instant::now() + WAIT;
        let mut events = self.events.lock().unwrap();
        while !events.iter().any(|e| matches!(e, PtyEvent::Exit { .. })) {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                panic!("the child did not end in time; output so far: {:?}", output_of(&events));
            }
            events = self.changed.wait_timeout(events, left).unwrap().0;
        }
        output_of(&events)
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

/// Runs `windows` (cmd.exe) or `unix` (sh) in a pseudo-terminal and returns everything it printed.
/// Current Windows asks the terminal for its cursor position as a child starts and waits for the reply;
/// xterm.js answers in the real app, so the sink answers here (the same way tests/pty_session.rs does).
fn run_and_read(unix: &str, windows: &str) -> String {
    let spec = if cfg!(windows) {
        SpawnSpec { program: "cmd.exe".into(), args: vec!["/c".into(), windows.into()], cwd: None, rows: 24, cols: 200 }
    } else {
        SpawnSpec { program: "/bin/sh".into(), args: vec!["-c".into(), unix.into()], cwd: None, rows: 24, cols: 200 }
    };
    let manager = Arc::new(PtyManager::new());
    let collector = Collector::new();
    let id_cell: Arc<Mutex<Option<u32>>> = Arc::new(Mutex::new(None));

    let record = Arc::clone(&collector);
    let answer_with = Arc::clone(&manager);
    let cell = Arc::clone(&id_cell);
    let sink: Sink = Arc::new(move |event| {
        if let PtyEvent::Output(bytes) = &event {
            if bytes.windows(4).any(|w| w == b"\x1b[6n") {
                let deadline = Instant::now() + Duration::from_secs(5);
                loop {
                    if let Some(id) = *cell.lock().unwrap() {
                        let _ = answer_with.write(id, b"\x1b[1;1R");
                        break;
                    }
                    if Instant::now() > deadline {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(5));
                }
            }
        }
        record.events.lock().unwrap().push(event);
        record.changed.notify_all();
    });
    let id = manager.spawn(spec, sink).expect("the child should start");
    *id_cell.lock().unwrap() = Some(id);
    collector.wait_for_exit()
}

/// Prints the variables whose names start with `prefixes`, between two markers, then the markers prove the
/// child really ran: a missing variable must never be confused with a child that printed nothing.
fn show_variables(prefixes: &[&str]) -> String {
    let unix = format!(
        "echo SCRUB-BEGIN; env | grep -E '^({})'; echo SCRUB-END",
        prefixes.join("|")
    );
    let windows = format!(
        "echo SCRUB-BEGIN & {} & echo SCRUB-END",
        prefixes.iter().map(|p| format!("set {p}")).collect::<Vec<_>>().join(" & ")
    );
    let output = run_and_read(&unix, &windows);
    assert!(output.contains("SCRUB-BEGIN"), "the child never started; output: {output:?}");
    assert!(output.contains("SCRUB-END"), "the child did not finish; output: {output:?}");
    output
}

fn assert_absent(output: &str, names: &[&str], values: &[&str]) {
    for name in names {
        assert!(!output.contains(&format!("{name}=")), "{name} reached the child; output: {output:?}");
    }
    for value in values {
        assert!(!output.contains(value), "a credential value reached the child ({value}); output: {output:?}");
    }
}

#[test]
fn terminal_children_do_not_inherit_vendor_credential_variables() {
    let _env = EnvGuard::set(&[
        ("ANTHROPIC_API_KEY", "sk-ant-scrub-test-key"),
        ("ANTHROPIC_AUTH_TOKEN", "scrub-test-auth-token"),
        ("CLAUDE_CODE_OAUTH_TOKEN", "scrub-test-oauth-token"),
        ("CODEX_API_KEY", "scrub-test-codex-key"),
    ]);
    let output = show_variables(&["ANTHROPIC", "CLAUDE_CODE", "CODEX"]);
    assert_absent(
        &output,
        &["ANTHROPIC_API_KEY", "ANTHROPIC_AUTH_TOKEN", "CLAUDE_CODE_OAUTH_TOKEN", "CODEX_API_KEY"],
        &["sk-ant-scrub-test-key", "scrub-test-auth-token", "scrub-test-oauth-token", "scrub-test-codex-key"],
    );
}

#[test]
fn every_anthropic_and_codex_prefixed_variable_is_removed_not_only_a_fixed_list() {
    let _env = EnvGuard::set(&[
        ("ANTHROPIC_BASE_URL", "https://scrub-test.invalid"),
        ("ANTHROPIC_MODEL", "scrub-test-model"),
        ("ANTHROPIC_SOMETHING_NEW", "scrub-test-new"),
        ("CODEX_HOME", "scrub-test-codex-home"),
        ("CODEX_SOMETHING_NEW", "scrub-test-codex-new"),
    ]);
    let output = show_variables(&["ANTHROPIC", "CODEX"]);
    assert_absent(
        &output,
        &["ANTHROPIC_BASE_URL", "ANTHROPIC_MODEL", "ANTHROPIC_SOMETHING_NEW", "CODEX_HOME", "CODEX_SOMETHING_NEW"],
        &["scrub-test.invalid", "scrub-test-model", "scrub-test-new", "scrub-test-codex-home", "scrub-test-codex-new"],
    );
}

// A scrub that cleared the whole environment would pass the two tests above, so this one holds the other
// side: ordinary variables must still reach the child.
#[test]
fn ordinary_variables_still_reach_the_child() {
    let _env = EnvGuard::set(&[("DCSCRUB_KEEP_ONE", "kept-7f3a"), ("DCSCRUB_KEEP_TWO", "kept-91bc")]);
    let output = show_variables(&["DCSCRUB_KEEP"]);
    assert!(output.contains("DCSCRUB_KEEP_ONE=kept-7f3a"), "an ordinary variable was lost; output: {output:?}");
    assert!(output.contains("DCSCRUB_KEEP_TWO=kept-91bc"), "an ordinary variable was lost; output: {output:?}");
}
