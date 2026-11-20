// The supervisor's event log (ADR 0006): every session's events in one SQLite file that is Dream Command's own,
// append-only, numbered per session without gaps. Everything here runs against a real file, a second connection to
// it, and a real process that is killed in the middle of writing.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use dream_command_lib::supervisor::event_log::{EventLog, LogError};
use dream_command_lib::supervisor::protocol::{EventKind, PROTOCOL_VERSION};
use rusqlite::Connection;

static NEXT: AtomicU32 = AtomicU32::new(0);

struct Dir(PathBuf);

impl Dir {
    fn new() -> Dir {
        let path = std::env::temp_dir().join(format!("dc-event-log-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::SeqCst)));
        std::fs::create_dir_all(&path).unwrap();
        Dir(path)
    }
    fn file(&self) -> PathBuf {
        self.0.join("sessions.db")
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn started() -> EventKind {
    EventKind::SessionStarted { backend: "claude".into(), cwd: "C:/work".into() }
}

fn said(text: &str) -> EventKind {
    EventKind::MessageSent { from: "owner".into(), text: text.into() }
}

fn raw(path: &Path) -> Connection {
    let c = Connection::open(path).unwrap();
    c.busy_timeout(Duration::from_secs(5)).unwrap();
    c
}

#[test]
fn each_session_is_numbered_from_one_and_the_numbers_are_its_own() {
    let dir = Dir::new();
    let mut log = EventLog::open(&dir.file()).unwrap();
    let a1 = log.append("a", 10, &started()).unwrap();
    let b1 = log.append("b", 11, &started()).unwrap();
    let a2 = log.append("a", 12, &said("x")).unwrap();
    assert_eq!((a1.seq, b1.seq, a2.seq), (1, 1, 2));
    assert_eq!(a2.session_id, "a");
    assert_eq!(a2.at_ms, 12);
    assert_eq!(a2.v, PROTOCOL_VERSION);
    assert_eq!(a2.kind, said("x"));
}

#[test]
fn read_gives_the_events_after_a_number_in_order_and_nothing_for_a_session_it_never_saw() {
    let dir = Dir::new();
    let mut log = EventLog::open(&dir.file()).unwrap();
    log.append("a", 1, &started()).unwrap();
    for n in 0..5 {
        log.append("a", 2 + n, &said(&format!("m{n}"))).unwrap();
    }
    let all = log.read("a", 0).unwrap();
    assert_eq!(all.iter().map(|e| e.seq).collect::<Vec<_>>(), vec![1, 2, 3, 4, 5, 6]);
    let later = log.read("a", 3).unwrap();
    assert_eq!(later.iter().map(|e| e.seq).collect::<Vec<_>>(), vec![4, 5, 6]);
    assert_eq!(later[0].kind, said("m2"));
    assert!(log.read("a", 6).unwrap().is_empty(), "nothing after the last");
    assert!(log.read("never", 0).unwrap().is_empty());
}

#[test]
fn sessions_come_back_in_the_order_they_began() {
    let dir = Dir::new();
    let mut log = EventLog::open(&dir.file()).unwrap();
    log.append("zeta", 1, &started()).unwrap();
    log.append("alpha", 2, &started()).unwrap();
    log.append("zeta", 3, &said("x")).unwrap();
    log.append("mid", 4, &started()).unwrap();
    assert_eq!(log.sessions().unwrap(), vec!["zeta".to_string(), "alpha".to_string(), "mid".to_string()]);
}

#[test]
fn what_was_written_is_read_back_exactly_after_the_log_is_closed_and_opened_again() {
    let dir = Dir::new();
    let texts = [
        "plain".to_string(),
        "line one\nline two\r\n\ttabbed".to_string(),
        "quotes \" and \\ backslashes and {\"json\":true}".to_string(),
        "unicode: caf\u{e9} \u{1F600} \u{4e2d}\u{6587} and a nul-free control \u{1b}[31m".to_string(),
        "x".repeat(1024 * 1024),
        String::new(),
    ];
    let written = {
        let mut log = EventLog::open(&dir.file()).unwrap();
        log.append("a", 1, &started()).unwrap();
        let mut out = Vec::new();
        for (i, t) in texts.iter().enumerate() {
            out.push(log.append("a", 2 + i as u64, &said(t)).unwrap());
        }
        out
    };
    let log = EventLog::open(&dir.file()).unwrap();
    let read = log.read("a", 1).unwrap();
    assert_eq!(read, written);
    let mut log = log;
    let next = log.append("a", 99, &said("after")).unwrap();
    assert_eq!(next.seq, 8, "the numbering goes on from the last one that was kept");
}

#[test]
fn every_kind_of_event_is_stored_and_read_back_the_same() {
    let dir = Dir::new();
    let mut log = EventLog::open(&dir.file()).unwrap();
    let kinds = vec![
        started(),
        said("hi"),
        EventKind::AgentText { text: "hello".into() },
        EventKind::TurnEnded { ok: true, reason: None },
        EventKind::TurnEnded { ok: false, reason: Some("boom".into()) },
        EventKind::ApprovalRequested { request_id: "r1".into(), tool: "Bash".into() },
        EventKind::ApprovalAnswered { request_id: "r1".into(), allow: false },
        EventKind::Interrupted {},
        EventKind::Suspended { reason: "idle".into() },
        EventKind::Resumed {},
        EventKind::BackendFailed { reason: "exited".into() },
        EventKind::SessionEnded { reason: "owner".into() },
    ];
    for k in &kinds {
        log.append("a", 1, k).unwrap();
    }
    let read: Vec<EventKind> = log.read("a", 0).unwrap().into_iter().map(|e| e.kind).collect();
    assert_eq!(read, kinds);
}

#[test]
fn a_session_with_no_name_is_refused_and_nothing_is_written() {
    let dir = Dir::new();
    let mut log = EventLog::open(&dir.file()).unwrap();
    assert!(matches!(log.append("", 1, &started()), Err(LogError::InvalidSession(_))));
    assert!(log.sessions().unwrap().is_empty());
}

#[test]
fn the_file_and_its_folders_are_made_when_they_are_not_there() {
    let dir = Dir::new();
    let nested = dir.0.join("one").join("two").join("sessions.db");
    let mut log = EventLog::open(&nested).unwrap();
    log.append("a", 1, &started()).unwrap();
    assert!(nested.is_file());
}

#[test]
fn an_event_cannot_be_changed_or_removed_through_the_database() {
    let dir = Dir::new();
    let mut log = EventLog::open(&dir.file()).unwrap();
    log.append("a", 1, &started()).unwrap();
    log.append("a", 2, &said("original")).unwrap();
    let before = log.read("a", 0).unwrap();

    let other = raw(&dir.file());
    for sql in [
        "UPDATE events SET kind_json = '{\"type\":\"resumed\"}' WHERE seq = 2",
        "UPDATE events SET seq = 9 WHERE seq = 2",
        "UPDATE events SET session_id = 'b'",
        "DELETE FROM events WHERE seq = 2",
        "DELETE FROM events",
    ] {
        let err = other.execute(sql, []).expect_err(sql);
        assert!(err.to_string().contains("append-only"), "{sql}: {err}");
    }
    assert_eq!(log.read("a", 0).unwrap(), before, "nothing changed");
}

#[test]
fn a_hole_in_a_sessions_numbers_is_named_and_the_other_sessions_are_still_usable() {
    let dir = Dir::new();
    {
        let mut log = EventLog::open(&dir.file()).unwrap();
        log.append("a", 1, &started()).unwrap();
        log.append("ok", 1, &started()).unwrap();
    }
    // the numbering is the log's own; a row put in by hand with a number skipped is damage
    raw(&dir.file())
        .execute("INSERT INTO events (session_id, seq, v, at_ms, kind_json) VALUES ('a', 3, 1, 5, '{\"type\":\"resumed\"}')", [])
        .unwrap();
    let mut log = EventLog::open(&dir.file()).expect("one damaged session does not stop the log opening");
    assert_eq!(log.damaged_sessions().unwrap(), vec!["a".to_string()]);
    assert!(matches!(log.read("a", 0), Err(LogError::Corrupt { .. })));
    assert!(matches!(log.append("a", 9, &said("x")), Err(LogError::Corrupt { .. })));
    assert_eq!(log.read("ok", 0).unwrap().len(), 1);
    log.append("ok", 2, &said("still works")).unwrap();
    assert_eq!(log.damaged_sessions().unwrap(), vec!["a".to_string()]);
}

#[test]
fn a_hole_made_while_the_log_is_open_is_found_when_that_session_is_read_and_not_skipped() {
    let dir = Dir::new();
    let mut log = EventLog::open(&dir.file()).unwrap();
    log.append("a", 1, &started()).unwrap();
    log.append("b", 1, &started()).unwrap();
    raw(&dir.file())
        .execute("INSERT INTO events (session_id, seq, v, at_ms, kind_json) VALUES ('a', 4, 1, 5, '{\"type\":\"resumed\"}')", [])
        .unwrap();
    assert!(matches!(log.read("a", 0), Err(LogError::Corrupt { .. })), "a read must not hand back a log with a hole as though it were whole");
    assert!(log.read("b", 0).is_ok(), "damage to one session does not hide another");
    assert!(matches!(log.append("a", 6, &said("x")), Err(LogError::Corrupt { .. })), "and nothing is added after a hole");
}

#[test]
fn a_row_that_is_not_an_event_is_reported_not_skipped() {
    let dir = Dir::new();
    let mut log = EventLog::open(&dir.file()).unwrap();
    log.append("a", 1, &started()).unwrap();
    raw(&dir.file()).execute("INSERT INTO events (session_id, seq, v, at_ms, kind_json) VALUES ('a', 2, 1, 5, 'not json')", []).unwrap();
    match log.read("a", 0) {
        Err(LogError::Corrupt { session_id, seq, .. }) => assert_eq!((session_id.as_str(), seq), ("a", Some(2))),
        other => panic!("expected the bad row to be reported, got {:?}", other.map(|v| v.len())),
    }
}

#[test]
fn a_file_that_is_not_a_database_is_an_error_and_is_left_as_it_was() {
    let dir = Dir::new();
    let junk = b"this is not a sqlite file, it is just some text that is long enough to look like a header ........".to_vec();
    std::fs::write(dir.file(), &junk).unwrap();
    assert!(matches!(EventLog::open(&dir.file()), Err(LogError::Sql(_))));
    assert_eq!(std::fs::read(dir.file()).unwrap(), junk);
}

#[test]
fn a_log_made_by_a_newer_layout_is_refused_and_not_written_to() {
    let dir = Dir::new();
    {
        let mut log = EventLog::open(&dir.file()).unwrap();
        log.append("a", 1, &started()).unwrap();
    }
    raw(&dir.file()).execute_batch("PRAGMA user_version = 2").unwrap();
    assert!(matches!(EventLog::open(&dir.file()), Err(LogError::UnsupportedLayout { found: 2, supported: 1 })));
    let version: i64 = raw(&dir.file()).query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
    assert_eq!(version, 2, "the refusal left the file's own version alone");
}

#[test]
fn two_writers_on_one_file_get_numbers_with_no_repeat_and_no_gap() {
    let dir = Dir::new();
    {
        let mut log = EventLog::open(&dir.file()).unwrap();
        log.append("a", 1, &started()).unwrap();
    }
    let handles: Vec<_> = (0..2)
        .map(|w| {
            let path = dir.file();
            std::thread::spawn(move || {
                let mut log = EventLog::open(&path).unwrap();
                for n in 0..40 {
                    log.append("a", 10, &said(&format!("w{w}-{n}"))).unwrap();
                }
            })
        })
        .collect();
    for h in handles {
        h.join().unwrap();
    }
    let log = EventLog::open(&dir.file()).unwrap();
    let all = log.read("a", 0).unwrap();
    assert_eq!(all.len(), 81);
    assert_eq!(all.iter().map(|e| e.seq).collect::<Vec<_>>(), (1..=81).collect::<Vec<u64>>());
    for w in 0..2 {
        let mine: Vec<String> = all
            .iter()
            .filter_map(|e| match &e.kind {
                EventKind::MessageSent { text, .. } if text.starts_with(&format!("w{w}-")) => Some(text.clone()),
                _ => None,
            })
            .collect();
        let expected: Vec<String> = (0..40).map(|n| format!("w{w}-{n}")).collect();
        assert_eq!(mine, expected, "each writer's own events keep their order");
    }
}

/// The body of the process that is killed: it opens the log named in the environment and appends until it is stopped.
#[test]
fn child_appends_until_it_is_killed() {
    let Ok(path) = std::env::var("DC_LOG_CHILD") else { return };
    let mut log = EventLog::open(Path::new(&path)).unwrap();
    log.append("a", 1, &started()).unwrap();
    let text = "y".repeat(8 * 1024);
    for n in 0.. {
        log.append("a", 2, &said(&format!("{n} {text}"))).unwrap();
    }
}

#[test]
fn a_process_killed_while_it_writes_leaves_a_log_that_opens_with_whole_events_and_goes_on_from_there() {
    let dir = Dir::new();
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "child_appends_until_it_is_killed", "--nocapture", "--test-threads=1"])
        .env("DC_LOG_CHILD", dir.file())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let seen = if dir.file().is_file() { EventLog::open(&dir.file()).ok().and_then(|l| l.read("a", 0).ok()).map_or(0, |v| v.len()) } else { 0 };
        if seen >= 25 {
            break;
        }
        assert!(Instant::now() < deadline, "the child never wrote 25 events (saw {seen})");
        assert!(child.try_wait().unwrap().is_none(), "the child ended on its own");
        std::thread::sleep(Duration::from_millis(20));
    }
    child.kill().unwrap();
    child.wait().unwrap();

    let mut log = EventLog::open(&dir.file()).expect("a log that was killed in the middle of a write still opens");
    let events = log.read("a", 0).unwrap();
    assert!(events.len() >= 25);
    assert_eq!(events.iter().map(|e| e.seq).collect::<Vec<_>>(), (1..=events.len() as u64).collect::<Vec<_>>(), "no gap and no repeat");
    for e in &events[1..] {
        match &e.kind {
            EventKind::MessageSent { text, .. } => assert_eq!(text.len(), format!("{} ", e.seq - 2).len() + 8 * 1024, "no event is cut short"),
            other => panic!("unexpected {other:?}"),
        }
    }
    let next = log.append("a", 3, &said("resumed")).unwrap();
    assert_eq!(next.seq, events.len() as u64 + 1);
}
