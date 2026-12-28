//! TEMPORARY probe (Dream Studio 3ac3a129): how much a pseudo-terminal holds when nobody reads the master.
#![cfg(unix)]
use portable_pty::{native_pty_system, CommandBuilder, PtySize};
use std::time::{Duration, Instant};

#[test]
fn probe_how_much_a_pty_holds_unread() {
    let mut report = String::new();
    for kib in [1usize, 2, 4, 8, 12, 16, 24, 32, 64] {
        let marker = std::env::temp_dir().join(format!("pty-probe-{}-{kib}", std::process::id()));
        std::fs::remove_file(&marker).ok();
        let pair = native_pty_system().openpty(PtySize { rows: 24, cols: 80, pixel_width: 0, pixel_height: 0 }).unwrap();
        let script = format!("dd if=/dev/zero bs=512 count={} 2>/dev/null; touch '{}'", kib * 2, marker.display());
        let mut cmd = CommandBuilder::new("/bin/sh");
        cmd.args(["-c", &script]);
        let mut child = pair.slave.spawn_command(cmd).unwrap();
        drop(pair.slave);
        let start = Instant::now();
        let mut done = false;
        while start.elapsed() < Duration::from_secs(2) {
            if marker.exists() { done = true; break; }
            std::thread::sleep(Duration::from_millis(20));
        }
        report.push_str(&format!("{kib}KiB:{} ", if done { "finished" } else { "BLOCKED" }));
        child.kill().ok();
        drop(pair.master);
        child.wait().ok();
        std::fs::remove_file(&marker).ok();
    }
    panic!("PROBE RESULT on {}: {report}", std::env::consts::OS);
}
