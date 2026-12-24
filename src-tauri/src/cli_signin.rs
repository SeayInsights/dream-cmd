//! A bounded check of the provider CLI's own sign-in state. The probe discards all output and
//! keeps only an outcome; credentials, account details and raw status output never enter this app.

use std::ffi::OsString;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::process_tree::ProcessTree;
use crate::supervisor::claude::launch::scrub_environment;
use crate::supervisor::codex::launch::environment as codex_environment;

const STATUS_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CliStatus {
    SignedIn,
    SignedOut,
    Missing,
    TimedOut,
    Unavailable,
}

pub fn claude_status(program: &Path) -> CliStatus {
    let mut kept = scrub_environment(std::env::vars_os()).kept;
    crate::profiles::overlay_backend("claude", &mut kept);
    probe(program, &["auth", "status", "--json"], &kept, STATUS_TIMEOUT)
}

pub fn codex_status(program: &Path) -> CliStatus {
    let mut kept = codex_environment(std::env::vars_os()).kept;
    crate::profiles::overlay_backend("codex", &mut kept);
    probe(program, &["login", "status"], &kept, STATUS_TIMEOUT)
}

/// Both CLIs return zero when signed in and one when signed out. Other failures remain unknown.
/// Stderr and stdout go straight to null, including any account details a CLI may print.
pub fn probe(program: &Path, args: &[&str], kept: &[(OsString, OsString)], timeout: Duration) -> CliStatus {
    let mut command = Command::new(program);
    command.args(args).env_clear().envs(kept.iter().map(|(name, value)| (name, value)));
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    ProcessTree::prepare(&mut command);
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return CliStatus::Missing,
        Err(_) => return CliStatus::Unavailable,
    };
    let tree = ProcessTree::adopt(&child);
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return match status.code() {
                Some(0) => CliStatus::SignedIn,
                Some(1) => CliStatus::SignedOut,
                _ => CliStatus::Unavailable,
            },
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
            Ok(None) => {
                tree.kill();
                let _ = child.kill();
                let _ = child.wait();
                return CliStatus::TimedOut;
            }
            Err(_) => {
                tree.kill();
                let _ = child.kill();
                let _ = child.wait();
                return CliStatus::Unavailable;
            }
        }
    }
}
