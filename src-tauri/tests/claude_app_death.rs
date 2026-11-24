//! What a backend's process does when the app itself dies (work order 5180c9e9, ADR 0018; the risk is recorded in
//! ADR 0017): a killed app runs no `Drop`, so the process of every session would be left running, with whatever it
//! started, unless the system ends it. On Windows a job object does (`process_tree.rs`); on Unix a process group does not
//! survive its parent's death, and this is a stated limit, not a tested property.

#![allow(unused_imports, dead_code)] // the tests are Windows-only: on Unix nothing here is used

mod support;

use std::io::{BufRead, BufReader};
use std::process::{Command, Stdio};
use std::time::Duration;

use support::{example, fake_claude, in_thread, process_alive, wait_gone, wait_until, within, Dir};

fn pid_in(said: &str, key: &str) -> u32 {
    let at = said.find(key).unwrap_or_else(|| panic!("no {key} in {said:?}")) + key.len();
    said[at..].chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse().unwrap()
}

fn kill_by_id(pid: u32) {
    #[cfg(windows)]
    let _ = Command::new("taskkill").args(["/PID", &pid.to_string(), "/T", "/F"]).stdout(Stdio::null()).stderr(Stdio::null()).status();
    #[cfg(unix)]
    let _ = Command::new("kill").args(["-9", &pid.to_string()]).status();
}

/// The stand-in app, ended when the test is over whatever the test did.
struct Host(std::process::Child);

impl Drop for Host {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Starts the stand-in app, waits until it has a backend with a grandchild, and returns the app and the two process ids.
/// The wait has a limit: a backend that never says anything is a test that fails, and not one that waits for ever.
fn app_with_a_session() -> (Host, u32, u32, Dir) {
    let dir = Dir::new();
    let mut host = Host(Command::new(example("claude_host")).arg(fake_claude()).arg(dir.path()).stdout(Stdio::piped()).stderr(Stdio::inherit()).spawn().expect("the stand-in app starts"));
    let stdout = host.0.stdout.take().unwrap();
    let first_line = in_thread(move || {
        let mut line = String::new();
        BufReader::new(stdout).read_line(&mut line).map(|_| line)
    });
    let line = within(&first_line, Duration::from_secs(30), "the stand-in app to print the process ids").expect("the app prints the process ids");
    assert!(line.contains("child=") && line.contains("self="), "{line:?}");
    let (child, claude) = (pid_in(&line, "child="), pid_in(&line, "self="));
    (host, claude, child, dir)
}

#[cfg(windows)]
#[test]
fn when_the_app_is_killed_the_process_of_its_session_and_what_that_started_go_with_it() {
    let (mut app, claude, child, _dir) = app_with_a_session();
    assert!(process_alive(claude) && process_alive(child), "both were running before the app was killed");
    app.0.kill().expect("the app is killed, as the system or a crash would");
    let _ = app.0.wait();
    wait_gone(claude);
    wait_gone(child);
}

/// The control: the same two processes with no job around them survive the death of their parent, so the test above
/// can fail, and what it proves is the job and not the way Windows treats a dead parent.
#[cfg(windows)]
#[test]
fn without_a_job_a_killed_parent_leaves_its_child_running() {
    let dir = Dir::new();
    let mut claude = Host(Command::new(fake_claude()).current_dir(dir.path()).args(["--session-id", "11111111-2222-4333-8444-555555555555"]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap());
    {
        use std::io::Write;
        let stdin = claude.0.stdin.as_mut().unwrap();
        stdin.write_all(b"{\"type\":\"user\",\"message\":{\"role\":\"user\",\"content\":\"spawn-child\"}}\n").unwrap();
        stdin.flush().unwrap();
    }
    let stdout = claude.0.stdout.take().unwrap();
    let first_said = in_thread(move || {
        let mut lines = BufReader::new(stdout);
        loop {
            let mut line = String::new();
            match lines.read_line(&mut line) {
                Ok(0) | Err(_) => return None,
                Ok(_) if line.contains("child=") => return Some(line),
                Ok(_) => {}
            }
        }
    });
    let said = within(&first_said, Duration::from_secs(30), "the stand-in to say where its child is").expect("the stand-in ended before it said");
    let child = pid_in(&said, "child=");
    claude.0.kill().unwrap();
    let _ = claude.0.wait();
    std::thread::sleep(Duration::from_millis(500));
    let survived = process_alive(child);
    kill_by_id(child);
    wait_until("the control's child to be cleaned up", Duration::from_secs(10), || !process_alive(child));
    assert!(survived, "a child outlives its killed parent when nothing holds them together");
}
