//! TEMPORARY probe (Dream Studio 3ac3a129): does a program that exits with unread output on its pty finish exiting?
#![cfg(unix)]
use portable_pty::{native_pty_system, CommandBuilder, PtySize};
use std::time::{Duration, Instant};

fn exits(bytes: usize, drop_master_first: bool) -> bool {
    let pair = native_pty_system().openpty(PtySize { rows: 24, cols: 80, pixel_width: 0, pixel_height: 0 }).unwrap();
    let script = if bytes == 0 { "true".to_string() } else { format!("dd if=/dev/zero bs={bytes} count=1 2>/dev/null") };
    let mut cmd = CommandBuilder::new("/bin/sh");
    cmd.args(["-c", &script]);
    let mut child = pair.slave.spawn_command(cmd).unwrap();
    drop(pair.slave);
    let mut master = Some(pair.master);
    if drop_master_first {
        std::thread::sleep(Duration::from_millis(500));
        master.take();
    }
    let start = Instant::now();
    let mut ended = false;
    while start.elapsed() < Duration::from_secs(3) {
        if child.try_wait().unwrap().is_some() { ended = true; break; }
        std::thread::sleep(Duration::from_millis(20));
    }
    if !ended {
        child.kill().ok();
        master.take();
        child.wait().ok();
    }
    ended
}

#[test]
fn probe_exit_with_unread_output() {
    let mut report = String::new();
    for bytes in [0usize, 16, 256, 1024] {
        report.push_str(&format!("{bytes}B unread: exits={} ; ", exits(bytes, false)));
    }
    report.push_str(&format!("1024B then master dropped: exits={}", exits(1024, true)));
    panic!("PROBE2 RESULT on {}: {report}", std::env::consts::OS);
}
