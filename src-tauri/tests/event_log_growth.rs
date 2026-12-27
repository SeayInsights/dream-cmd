//! A measurement, not a check: how the session log behaves as it grows. Run by hand:
//! `cargo test --manifest-path src-tauri/Cargo.toml --test event_log_growth -- --ignored --nocapture`
//! It is ignored in the ordinary run because it takes seconds and its numbers depend on the machine.

use dream_command_lib::supervisor::event_log::EventLog;
use dream_command_lib::supervisor::protocol::EventKind;
use std::time::Instant;

#[test]
#[ignore = "a measurement; run by hand with --ignored --nocapture"]
fn how_the_log_grows_and_what_opening_and_replaying_a_long_session_costs() {
    let dir = std::env::temp_dir().join(format!("dream-cmd-growth-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("sessions.db");
    let reply = "a typical agent reply of about two hundred characters ".repeat(4);
    for events in [1_000usize, 10_000, 50_000] {
        let _ = std::fs::remove_file(&path);
        let mut log = EventLog::open(&path).unwrap();
        let started = Instant::now();
        let mut chunk = Instant::now();
        for i in 0..events {
            if i > 0 && i % 10_000 == 0 {
                println!("         events {}..{}: {:?} to append (a slowing append means the log's cost grows with its size)", i - 10_000, i, chunk.elapsed());
                chunk = Instant::now();
            }
            let kind = if i % 3 == 0 { EventKind::MessageSent { from: "owner".into(), text: "do the next step".into() } } else { EventKind::AgentText { text: reply.clone() } };
            log.append("s1", i as u64, &kind).unwrap();
        }
        let append = started.elapsed();
        drop(log);
        let bytes = std::fs::metadata(&path).unwrap().len();
        let opened = Instant::now();
        let log = EventLog::open(&path).unwrap();
        let open = opened.elapsed();
        let read_all = Instant::now();
        let all = log.read("s1", 0).unwrap().len();
        let read_all = read_all.elapsed();
        let read_tail = Instant::now();
        let tail = log.read("s1", (events as u64).saturating_sub(100)).unwrap().len();
        let read_tail = read_tail.elapsed();
        println!(
            "{events:>6} events: file {:>6.1} MB ({} bytes/event); append {:?} total; open {:?}; read all {all} in {:?}; read last {tail} in {:?}",
            bytes as f64 / 1_048_576.0,
            bytes / events as u64,
            append,
            open,
            read_all,
            read_tail
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}
