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
    /// A directory that did not exist a moment ago. The name carries the process id, the time and a count, and the directory
    /// is made exclusively: a process id is reused by Windows, and a directory left by an earlier process with the same id must
    /// never be taken for a new one (it would hold that run's database).
    fn new() -> Dir {
        loop {
            let n = NEXT.fetch_add(1, Ordering::SeqCst);
            let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
            let path = std::env::temp_dir().join(format!("dc-event-log-{}-{}-{}", std::process::id(), stamp, n));
            match std::fs::create_dir(&path) {
                Ok(()) => return Dir(path),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => panic!("cannot make a test directory: {e}"),
            }
        }
    }
    fn file(&self) -> PathBuf {
        self.0.join("sessions.db")
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        // Windows keeps a file open until its last handle is gone, which can be a moment after the owner is dropped
        for _ in 0..40 {
            if std::fs::remove_dir_all(&self.0).is_ok() || !self.0.exists() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        eprintln!("test directory left behind: {}", self.0.display());
    }
}

#[cfg(windows)]
struct DirectoryLink(PathBuf);

#[cfg(windows)]
impl Drop for DirectoryLink {
    fn drop(&mut self) {
        std::fs::remove_dir(&self.0).expect("remove directory link without traversing its target");
    }
}

#[cfg(windows)]
fn create_test_symlink(target: &Path, link: &Path) -> bool {
    match std::os::windows::fs::symlink_dir(target, link) {
        Ok(()) => true,
        Err(error) if error.raw_os_error() == Some(1314) => {
            eprintln!("directory symlink case unavailable: Windows privilege 1314; the mandatory junction case still runs");
            false
        }
        Err(error) => panic!("cannot create test directory symlink: {error}"),
    }
}

#[cfg(unix)]
fn create_test_symlink(target: &Path, link: &Path) -> bool {
    std::os::unix::fs::symlink(target, link).expect("create test directory symlink");
    true
}

fn started() -> EventKind {
    EventKind::SessionStarted { backend: "claude".into(), cwd: "C:/work".into(), agent_id: None, model: None }
}

fn started_in(path: &Path) -> EventKind {
    EventKind::SessionStarted { backend: "codex".into(), cwd: path.to_string_lossy().into_owned(), agent_id: Some("agent-a".into()), model: None }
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
fn thread_layout_migrates_v1_without_losing_events() {
    let dir = Dir::new();
    let first = {
        let mut log = EventLog::open(&dir.file()).unwrap();
        log.append("old", 1, &started()).unwrap()
    };
    // Retain the original event table and triggers, but remove the v2 additions to model an installed v1 file.
    let conn = raw(&dir.file());
    conn.execute_batch("DROP TABLE thread_sessions; DROP TABLE threads; PRAGMA user_version = 1;").unwrap();
    drop(conn);
    let mut log = EventLog::open(&dir.file()).unwrap();
    assert_eq!(log.read("old", 0).unwrap(), vec![first]);
    assert_eq!(raw(&dir.file()).query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), 2);
    log.append("old", 2, &said("still works")).unwrap();
    assert_eq!(log.read("old", 0).unwrap().len(), 2);
    let conn = raw(&dir.file());
    conn.execute_batch("PRAGMA user_version = 3").unwrap();
    drop(conn);
    assert!(matches!(EventLog::open(&dir.file()), Err(LogError::UnsupportedLayout { found: 3, supported: 2 })));
    assert_eq!(raw(&dir.file()).query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), 3);
}

#[test]
fn child_migrates_v1_until_it_is_killed() {
    let Ok(path) = std::env::var("DC_MIGRATION_CHILD") else { return };
    EventLog::open(Path::new(&path)).unwrap();
}

#[test]
fn migration_v1_to_v2_is_atomic_under_process_crash() {
    let dir = Dir::new();
    let old = {
        let mut log = EventLog::open(&dir.file()).unwrap();
        log.append("old", 1, &started()).unwrap()
    };
    let conn = raw(&dir.file());
    conn.execute_batch("DROP TABLE thread_sessions; DROP TABLE threads; PRAGMA user_version = 1; PRAGMA wal_checkpoint(TRUNCATE); PRAGMA journal_mode = DELETE;").unwrap();
    drop(conn);

    // A reader holds a shared lock in rollback-journal mode. The migrating child can begin
    // its transaction and write the schema, but cannot commit it while this reader is open.
    let reader = raw(&dir.file());
    reader.execute_batch("BEGIN DEFERRED").unwrap();
    assert_eq!(reader.query_row("SELECT count(*) FROM events", [], |r| r.get::<_, i64>(0)).unwrap(), 1);
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "child_migrates_v1_until_it_is_killed", "--nocapture", "--test-threads=1"])
        .env("DC_MIGRATION_CHILD", dir.file())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let journal = dir.0.join("sessions.db-journal");
    let deadline = Instant::now() + Duration::from_secs(15);
    while !journal.exists() {
        assert!(Instant::now() < deadline, "migration never entered its write transaction");
        assert!(child.try_wait().unwrap().is_none(), "migration ended before the held reader allowed a commit");
        std::thread::sleep(Duration::from_millis(10));
    }
    std::thread::sleep(Duration::from_millis(50));
    assert!(child.try_wait().unwrap().is_none(), "migration committed despite the held reader");
    child.kill().unwrap();
    child.wait().unwrap();
    reader.execute_batch("ROLLBACK").unwrap();
    drop(reader);

    let before = raw(&dir.file());
    assert_eq!(before.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), 1);
    assert_eq!(before.query_row("SELECT count(*) FROM sqlite_master WHERE name = 'threads' OR name = 'thread_sessions'", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
    drop(before);
    let mut recovered = EventLog::open(&dir.file()).unwrap();
    assert_eq!(recovered.read("old", 0).unwrap(), vec![old]);
    assert_eq!(raw(&dir.file()).query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0)).unwrap(), 2);
    recovered.append("old", 2, &said("after recovery")).unwrap();
}

#[test]
fn thread_store_pages_members_in_global_order() {
    let dir = Dir::new();
    let workspace = dir.0.join("workspace");
    let other = dir.0.join("other");
    std::fs::create_dir_all(&workspace).unwrap();
    std::fs::create_dir_all(&other).unwrap();
    let mut log = EventLog::open(&dir.file()).unwrap();
    log.append("claude", 1, &started_in(&workspace)).unwrap();
    log.append("claude", 2, &said("before attachment")).unwrap();
    log.append("codex", 3, &started_in(&workspace)).unwrap();
    log.append("elsewhere", 4, &started_in(&other)).unwrap();
    let thread = log.create_thread("thread-1", "Build together", &workspace, 5).unwrap();
    assert_eq!(thread.workspace_cwd, std::fs::canonicalize(&workspace).unwrap().to_string_lossy());
    assert_eq!(log.list_threads(&workspace, 10).unwrap(), vec![thread]);
    assert!(log.list_threads(&other, 10).unwrap().is_empty());
    let before = log.attach_session("thread-1", "claude", &workspace).unwrap();
    assert!(before >= 4);
    assert_eq!(log.attach_session("thread-1", "codex", &workspace.join(".")).unwrap(), before);
    let members = log.thread_members("thread-1", &workspace, None, 200).unwrap();
    assert_eq!(members.iter().map(|m| m.session_id.as_str()).collect::<Vec<_>>(), vec!["claude", "codex"]);
    assert!(members.iter().all(|m| m.attached_after_event_id == before));
    assert_eq!(log.thread_members("thread-1", &workspace, Some("claude"), 1).unwrap()[0].session_id, "codex");
    assert!(matches!(log.thread_members("thread-1", &other, None, 200), Err(LogError::WorkspaceMismatch)));
    assert!(matches!(log.attach_session("thread-1", "elsewhere", &workspace), Err(LogError::WorkspaceMismatch)));
    assert!(matches!(log.attach_session("thread-1", "missing", &workspace), Err(LogError::SessionNotFound(_))));
    let a = log.append("claude", 6, &said("to claude")).unwrap();
    let b = log.append("codex", 7, &said("to codex")).unwrap();
    let c = log.append("claude", 8, &EventKind::AgentText { text: "answer".into() }).unwrap();
    let first = log.read_thread("thread-1", &workspace, 0, 2).unwrap();
    assert_eq!(first.len(), 2);
    assert_eq!(first.iter().map(|row| row.event.clone()).collect::<Vec<_>>(), vec![a, b]);
    let second = log.read_thread("thread-1", &workspace, first[1].id, 2).unwrap();
    assert_eq!(second.len(), 1);
    assert_eq!(second[0].event, c);
    assert!(second[0].id > first[1].id && first[1].id > first[0].id);
    assert_eq!(log.read_thread_before("thread-1", &workspace, None, 2).unwrap(), vec![first[1].clone(), second[0].clone()]);
    assert_eq!(log.read_thread_before("thread-1", &workspace, Some(first[1].id), 2).unwrap(), vec![first[0].clone()]);
    assert!(log.read_thread("thread-1", &workspace, second[0].id, 2).unwrap().is_empty());
    assert!(matches!(log.read_thread("thread-1", &other, 0, 2), Err(LogError::WorkspaceMismatch)));
    log.create_thread("thread-2", "Another", &workspace, 9).unwrap();
    assert!(matches!(log.attach_session("thread-2", "claude", &workspace), Err(LogError::AlreadyAttached(_))));
    assert!(log.read_thread("thread-2", &workspace, 0, 2).unwrap().is_empty());
}

#[test]
fn an_editing_worktree_of_this_workspace_can_join_the_conversation() {
    let dir = Dir::new();
    let workspace = dir.0.join("workspace");
    let worktree = workspace.join(".dream-command").join("sessions").join("s1");
    let nested = worktree.join("deeper");
    let foreign = dir.0.join("other").join(".dream-command").join("sessions").join("s1");
    let dotted = workspace.join(".dream-command").join("sessions").join("s.1");
    std::fs::create_dir_all(&nested).unwrap();
    std::fs::create_dir_all(&foreign).unwrap();
    std::fs::create_dir_all(&dotted).unwrap();
    let mut log = EventLog::open(&dir.file()).unwrap();
    log.append("editor", 1, &started_in(&worktree)).unwrap();
    log.append("deep", 2, &started_in(&nested)).unwrap();
    log.append("foreign", 3, &started_in(&foreign)).unwrap();
    log.append("dotted", 4, &started_in(&dotted)).unwrap();
    log.create_thread("room", "Talk", &workspace, 1).unwrap();
    assert!(log.attach_session("room", "editor", &workspace).is_ok());
    assert!(matches!(log.attach_session("room", "deep", &workspace), Err(LogError::WorkspaceMismatch)));
    assert!(matches!(log.attach_session("room", "foreign", &workspace), Err(LogError::WorkspaceMismatch)));
    assert!(matches!(log.attach_session("room", "dotted", &workspace), Err(LogError::WorkspaceMismatch)));
}

#[test]
fn thread_read_does_not_skip_late_committed_lower_id() {
    let dir = Dir::new();
    let workspace = dir.0.join("workspace");
    std::fs::create_dir_all(&workspace).unwrap();
    let mut log = EventLog::open(&dir.file()).unwrap();
    log.append("a", 1, &started_in(&workspace)).unwrap();
    log.append("b", 2, &started_in(&workspace)).unwrap();
    log.create_thread("shared", "Shared", &workspace, 3).unwrap();
    log.attach_session("shared", "a", &workspace).unwrap();
    log.attach_session("shared", "b", &workspace).unwrap();

    let writer = raw(&dir.file());
    writer.execute_batch("BEGIN IMMEDIATE").unwrap();
    writer.execute(
        "INSERT INTO events (session_id, seq, v, at_ms, kind_json) VALUES (?1, 2, 1, 4, ?2)",
        rusqlite::params!["a", serde_json::to_string(&said("first commit")).unwrap()],
    ).unwrap();
    let first_id = writer.last_insert_rowid() as u64;
    let path = dir.file();
    let waiting = std::thread::spawn(move || {
        let mut other = EventLog::open(&path).unwrap();
        other.append("b", 5, &said("second commit")).unwrap();
    });
    assert!(log.read_thread("shared", &workspace, 0, 200).unwrap().is_empty(), "uncommitted events are invisible");
    writer.execute_batch("COMMIT").unwrap();
    waiting.join().unwrap();
    let events = log.read_thread("shared", &workspace, 0, 200).unwrap();
    assert_eq!(events.iter().map(|row| row.id).collect::<Vec<_>>(), vec![first_id, first_id + 1]);
    assert_eq!(events[0].event.kind, said("first commit"));
    assert_eq!(events[1].event.kind, said("second commit"));
    assert_eq!(log.read_thread("shared", &workspace, first_id, 200).unwrap().len(), 1);
}

#[test]
fn thread_store_concurrent_attach_has_one_membership() {
    let dir = Dir::new();
    let workspace = dir.0.join("workspace");
    std::fs::create_dir_all(&workspace).unwrap();
    let mut log = EventLog::open(&dir.file()).unwrap();
    log.append("agent", 1, &started_in(&workspace)).unwrap();
    log.create_thread("one", "One", &workspace, 2).unwrap();
    log.create_thread("two", "Two", &workspace, 3).unwrap();
    drop(log);
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
    let handles: Vec<_> = ["one", "two"].into_iter().map(|id| {
        let path = dir.file();
        let workspace = workspace.clone();
        let barrier = barrier.clone();
        std::thread::spawn(move || {
            let mut log = EventLog::open(&path).unwrap();
            barrier.wait();
            log.attach_session(id, "agent", &workspace)
        })
    }).collect();
    let results: Vec<_> = handles.into_iter().map(|handle| handle.join().unwrap()).collect();
    assert_eq!(results.iter().filter(|result| result.is_ok()).count(), 1);
    assert_eq!(results.iter().filter(|result| matches!(result, Err(LogError::AlreadyAttached(_)))).count(), 1);
    let log = EventLog::open(&dir.file()).unwrap();
    assert_eq!(log.thread_members("one", &workspace, None, 200).unwrap().len() + log.thread_members("two", &workspace, None, 200).unwrap().len(), 1);
    let stored_thread: String = raw(&dir.file()).query_row(
        "SELECT thread_id FROM thread_sessions WHERE session_id = 'agent'",
        [],
        |r| r.get(0),
    ).unwrap();
    let other = if stored_thread == "one" { "two" } else { "one" };
    assert!(raw(&dir.file()).execute(
        "INSERT INTO thread_sessions (session_id, thread_id, attached_after_event_id) VALUES ('agent', ?1, 0)",
        [other],
    ).is_err(), "the database itself refuses a second membership");
}

#[test]
fn attach_boundary_is_atomic_with_a_racing_event() {
    for round in 0..20 {
        let dir = Dir::new();
        let workspace = dir.0.join("workspace");
        std::fs::create_dir(&workspace).unwrap();
        let mut setup = EventLog::open(&dir.file()).unwrap();
        setup.append("agent", 1, &started_in(&workspace)).unwrap();
        setup.create_thread("room", "Shared", &workspace, 2).unwrap();
        drop(setup);

        let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
        let mut writer = EventLog::open(&dir.file()).unwrap();
        let mut attacher = EventLog::open(&dir.file()).unwrap();
        let write_barrier = barrier.clone();
        let write = std::thread::spawn(move || {
            write_barrier.wait();
            writer.append("agent", 3, &said("racing message")).unwrap();
        });
        let attach = std::thread::spawn(move || {
            barrier.wait();
            attacher.attach_session("room", "agent", &workspace).unwrap()
        });
        write.join().unwrap();
        let boundary = attach.join().unwrap();
        let conn = raw(&dir.file());
        let message_id: u64 = conn.query_row(
            "SELECT id FROM events WHERE session_id = 'agent' AND seq = 2",
            [],
            |r| r.get::<_, i64>(0),
        ).unwrap() as u64;
        let log = EventLog::open(&dir.file()).unwrap();
        let visible = log.read_thread("room", &dir.0.join("workspace"), 0, 200).unwrap();
        assert_eq!(visible.iter().map(|row| row.id).collect::<Vec<_>>(), if message_id > boundary { vec![message_id] } else { vec![] }, "round {round}: attachment must include only events committed after its boundary");
        assert_eq!(log.thread_members("room", &dir.0.join("workspace"), None, 200).unwrap()[0].attached_after_event_id, boundary);
    }
}

#[test]
fn attach_rejects_other_folder_even_with_equivalent_path_spellings() {
    let dir = Dir::new();
    let workspace = dir.0.join("workspace");
    let other = dir.0.join("other");
    let prefix = dir.0.join("workspace-other");
    std::fs::create_dir_all(workspace.join("child")).unwrap();
    std::fs::create_dir_all(other.join("child")).unwrap();
    std::fs::create_dir(&prefix).unwrap();
    let mut log = EventLog::open(&dir.file()).unwrap();
    log.append("same", 1, &started_in(&workspace.join("."))).unwrap();
    log.append("foreign", 2, &started_in(&other.join("."))).unwrap();
    log.create_thread("room", "Shared", &workspace, 3).unwrap();

    let trailing_separator = PathBuf::from(format!("{}{}", workspace.display(), std::path::MAIN_SEPARATOR));
    for equivalent in [workspace.clone(), workspace.join("."), workspace.join("child").join(".."), trailing_separator] {
        assert_eq!(log.list_threads(&equivalent, 10).unwrap().len(), 1);
        assert!(matches!(log.attach_session("room", "foreign", &equivalent), Err(LogError::WorkspaceMismatch)));
    }
    log.attach_session("room", "same", &workspace.join("child").join("..")).unwrap();
    for equivalent_other in [other.clone(), other.join("."), other.join("child").join("..")] {
        assert!(log.list_threads(&equivalent_other, 10).unwrap().is_empty());
        assert!(matches!(log.thread_members("room", &equivalent_other, None, 10), Err(LogError::WorkspaceMismatch)));
        assert!(matches!(log.read_thread("room", &equivalent_other, 0, 10), Err(LogError::WorkspaceMismatch)));
    }
    assert!(matches!(log.thread_members("room", &prefix, None, 10), Err(LogError::WorkspaceMismatch)), "a shared path prefix is not the same folder");

    #[cfg(windows)]
    assert_eq!(log.list_threads(&workspace.with_file_name("WORKSPACE"), 10).unwrap().len(), 1, "Windows folder spelling is case-insensitive");
    #[cfg(windows)]
    {
        let verbatim = std::fs::canonicalize(&workspace).unwrap();
        assert!(verbatim.to_string_lossy().starts_with(r"\\?\"), "Windows canonical path uses the verbatim prefix");
        assert_eq!(log.list_threads(&verbatim, 10).unwrap().len(), 1);
        assert!(matches!(log.attach_session("room", "foreign", &verbatim), Err(LogError::WorkspaceMismatch)));
    }

    let alias = dir.0.join("workspace-alias");
    let alias_created = create_test_symlink(&workspace, &alias);
    if alias_created {
        #[cfg(windows)]
        let _alias_guard = DirectoryLink(alias.clone());
        assert_eq!(log.list_threads(&alias, 10).unwrap().len(), 1, "an alias to the same folder resolves to its canonical path");
        assert_eq!(log.thread_members("room", &alias, None, 10).unwrap().len(), 1);
        assert!(log.read_thread("room", &alias, 0, 10).is_ok());
    }

    let foreign_alias = dir.0.join("other-alias");
    if create_test_symlink(&other, &foreign_alias) {
        #[cfg(windows)]
        let _foreign_alias_guard = DirectoryLink(foreign_alias.clone());
        log.append("foreign-alias", 4, &started_in(&foreign_alias)).unwrap();
        assert!(matches!(log.attach_session("room", "foreign-alias", &workspace), Err(LogError::WorkspaceMismatch)));
        assert!(matches!(log.thread_members("room", &foreign_alias, None, 10), Err(LogError::WorkspaceMismatch)));
        assert!(matches!(log.read_thread("room", &foreign_alias, 0, 10), Err(LogError::WorkspaceMismatch)));
    }

    #[cfg(windows)]
    {
        let junction = dir.0.join("other-junction");
        let created = Command::new("cmd").args(["/D", "/C", "mklink", "/J"]).arg(&junction).arg(&other).output().unwrap();
        assert!(created.status.success(), "Windows must create a junction for this path-scope test");
        let _junction_guard = DirectoryLink(junction.clone());
        log.append("foreign-junction", 5, &started_in(&junction)).unwrap();
        assert!(matches!(log.attach_session("room", "foreign-junction", &workspace), Err(LogError::WorkspaceMismatch)));
        assert!(matches!(log.thread_members("room", &junction, None, 10), Err(LogError::WorkspaceMismatch)));
        assert!(matches!(log.read_thread("room", &junction, 0, 10), Err(LogError::WorkspaceMismatch)));
    }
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
        EventKind::ApprovalRequested { request_id: "r1".into(), tool: "Bash".into(), detail: None },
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

/// Drops the trigger that keeps numbers whole, as someone with the file could, so that a hole can be made by hand.
fn tamper_with_numbers(path: &Path) -> Connection {
    let c = raw(path);
    c.execute_batch("DROP TRIGGER events_next_number").unwrap();
    c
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
    tamper_with_numbers(&dir.file())
        .execute("INSERT INTO events (session_id, seq, v, at_ms, kind_json) VALUES ('a', 3, 1, 5, '{\"type\":\"resumed\"}')", [])
        .unwrap();
    let mut log = EventLog::open(&dir.file()).expect("one damaged session does not stop the log opening");
    assert_eq!(log.damaged_sessions().unwrap(), vec!["a".to_string()]);
    assert!(matches!(log.read("a", 0), Err(LogError::Corrupt { .. })));
    assert!(matches!(log.append("a", 9, &said("x")), Err(LogError::Corrupt { .. })), "a handle that has not seen the session whole does not add to it");
    assert!(matches!(log.append("a", 10, &said("y")), Err(LogError::Corrupt { .. })), "and a refusal is not remembered as a check that passed: the second try is refused too");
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
    tamper_with_numbers(&dir.file())
        .execute("INSERT INTO events (session_id, seq, v, at_ms, kind_json) VALUES ('a', 4, 1, 5, '{\"type\":\"resumed\"}')", [])
        .unwrap();
    assert!(matches!(log.read("a", 0), Err(LogError::Corrupt { .. })), "a read must not hand back a log with a hole as though it were whole");
    assert!(log.read("b", 0).is_ok(), "damage to one session does not hide another");
    // a handle that already appended to the session checked it once and then relies on the triggers, so it does not see a
    // hole made by hand afterwards and its append goes on, in one lookup of the last number and not a count of the session
    // (as the module says; a handle that opens afterwards refuses, below)
    assert_eq!(log.append("a", 9, &said("after the hole")).unwrap().seq, 5);
    drop(log);
    let mut reopened = EventLog::open(&dir.file()).unwrap();
    assert_eq!(reopened.damaged_sessions().unwrap(), vec!["a".to_string()]);
    assert!(matches!(reopened.append("a", 6, &said("x")), Err(LogError::Corrupt { .. })), "and nothing is added after a hole by a handle that opens it");
}

#[test]
fn a_tail_read_of_a_session_with_a_hole_inside_the_part_it_returns_is_refused() {
    let dir = Dir::new();
    let mut log = EventLog::open(&dir.file()).unwrap();
    log.append("a", 1, &started()).unwrap();
    log.append("a", 2, &said("two")).unwrap();
    tamper_with_numbers(&dir.file())
        .execute("INSERT INTO events (session_id, seq, v, at_ms, kind_json) VALUES ('a', 5, 1, 5, '{\"type\":\"resumed\"}')", [])
        .unwrap();
    assert!(matches!(log.read("a", 2), Err(LogError::Corrupt { seq: Some(5), .. })), "after 2 the next must be 3");
    assert!(matches!(log.read("a", 1), Err(LogError::Corrupt { .. })));
}

#[test]
fn an_insert_that_is_not_the_next_number_is_refused_including_one_that_replaces_a_stored_event() {
    let dir = Dir::new();
    let mut log = EventLog::open(&dir.file()).unwrap();
    log.append("s", 1, &started()).unwrap();
    log.append("s", 2, &said("approve the deploy")).unwrap();
    let before = log.read("s", 0).unwrap();
    let other = raw(&dir.file());
    for sql in [
        // a rewrite of event 2 by conflict resolution, which a trigger on DELETE alone does not see
        "INSERT OR REPLACE INTO events (session_id, seq, v, at_ms, kind_json) VALUES ('s', 2, 1, 9, '{\"type\":\"message_sent\",\"from\":\"owner\",\"text\":\"deny the deploy\"}')",
        "REPLACE INTO events (session_id, seq, v, at_ms, kind_json) VALUES ('s', 1, 1, 9, '{\"type\":\"resumed\"}')",
        "INSERT OR IGNORE INTO events (session_id, seq, v, at_ms, kind_json) VALUES ('s', 2, 1, 9, '{\"type\":\"resumed\"}')",
        // a number skipped, a number repeated, a session that does not begin at 1
        "INSERT INTO events (session_id, seq, v, at_ms, kind_json) VALUES ('s', 4, 1, 9, '{\"type\":\"resumed\"}')",
        "INSERT INTO events (session_id, seq, v, at_ms, kind_json) VALUES ('s', 2, 1, 9, '{\"type\":\"resumed\"}')",
        "INSERT INTO events (session_id, seq, v, at_ms, kind_json) VALUES ('new', 2, 1, 9, '{\"type\":\"resumed\"}')",
    ] {
        let err = other.execute(sql, []).expect_err(sql);
        assert!(err.to_string().contains("append-only"), "{sql}: {err}");
    }
    assert_eq!(log.read("s", 0).unwrap(), before, "nothing changed, and replay still says what it said");
    // the next number is still accepted
    other.execute("INSERT INTO events (session_id, seq, v, at_ms, kind_json) VALUES ('s', 3, 1, 9, '{\"type\":\"resumed\"}')", []).unwrap();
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
fn an_event_written_by_another_protocol_version_is_reported_and_not_served_as_this_one() {
    let dir = Dir::new();
    let mut log = EventLog::open(&dir.file()).unwrap();
    log.append("a", 1, &started()).unwrap();
    raw(&dir.file()).execute("INSERT INTO events (session_id, seq, v, at_ms, kind_json) VALUES ('a', 2, 2, 5, '{\"type\":\"resumed\"}')", []).unwrap();
    match log.read("a", 0) {
        Err(LogError::Corrupt { seq, why, .. }) => {
            assert_eq!(seq, Some(2));
            assert!(why.contains("version 2"), "{why}");
        }
        other => panic!("expected the other version to be reported, got {:?}", other.map(|v| v.len())),
    }
}

#[test]
fn a_database_that_is_not_the_log_is_refused_without_a_byte_changed_even_when_it_has_a_table_called_events() {
    for setup in ["CREATE TABLE events (x INTEGER); INSERT INTO events VALUES (1);", "CREATE TABLE notes (body TEXT);"] {
        let dir = Dir::new();
        {
            let c = raw(&dir.file());
            c.execute_batch(setup).unwrap();
        }
        let before = std::fs::read(dir.file()).unwrap();
        assert!(matches!(EventLog::open(&dir.file()), Err(LogError::NotALog(_))), "{setup}");
        assert_eq!(std::fs::read(dir.file()).unwrap(), before, "{setup}: the file was left as it was");
        assert!(!dir.0.join("sessions.db-wal").exists(), "and no write-ahead file was made");
    }
}

#[test]
fn a_session_can_be_appended_to_only_where_the_writer_last_saw_it() {
    let dir = Dir::new();
    let mut a = EventLog::open(&dir.file()).unwrap();
    let mut b = EventLog::open(&dir.file()).unwrap();
    // two writers each believe the session does not exist: exactly one gets to start it
    let first = a.append_after("s", 0, 1, &started()).unwrap();
    assert_eq!(first.seq, 1);
    assert_eq!(b.append_after("s", 0, 2, &started()), Err(LogError::Conflict { session_id: "s".into(), expected: 0, found: 1 }));
    assert_eq!(a.read("s", 0).unwrap().len(), 1, "the refused append wrote nothing");
    // and one that has seen what the other added may go on
    assert_eq!(b.append_after("s", 1, 3, &said("x")).unwrap().seq, 2);
    assert_eq!(a.append_after("s", 1, 4, &said("stale")), Err(LogError::Conflict { session_id: "s".into(), expected: 1, found: 2 }));
    assert_eq!(a.append_after("s", 2, 5, &said("current")).unwrap().seq, 3);
    assert_eq!(a.read("s", 0).unwrap().len(), 3);
}

#[test]
fn two_writers_racing_to_begin_one_session_leave_one_start_and_a_log_that_replays() {
    for round in 0..25 {
        let dir = Dir::new();
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
        // opened here, so that a failure to open cannot leave the other thread waiting at the barrier for ever
        let logs: Vec<EventLog> = (0..2).map(|_| EventLog::open(&dir.file()).unwrap()).collect();
        let handles: Vec<_> = logs
            .into_iter()
            .enumerate()
            .map(|(w, mut log)| {
                let barrier = barrier.clone();
                std::thread::spawn(move || {
                    barrier.wait();
                    log.append_after("s", 0, w as u64, &started()).is_ok()
                })
            })
            .collect();
        let wins: usize = handles.into_iter().map(|h| h.join().unwrap() as usize).sum();
        assert_eq!(wins, 1, "round {round}: exactly one writer began the session");
        let log = EventLog::open(&dir.file()).unwrap();
        assert!(log.damaged_sessions().unwrap().is_empty());
        assert_eq!(log.read("s", 0).unwrap().len(), 1);
    }
}

#[test]
fn the_log_says_what_it_writes_with_so_a_claim_about_durability_can_be_tested() {
    let dir = Dir::new();
    let log = EventLog::open(&dir.file()).unwrap();
    // write-ahead logging, and every commit synced to disk (synchronous = FULL is 2)
    assert_eq!(log.durability().unwrap(), ("wal".to_string(), 2));
    // the journal mode is kept in the file, so another connection sees it too
    let mode: String = raw(&dir.file()).query_row("PRAGMA journal_mode", [], |r| r.get(0)).unwrap();
    assert_eq!(mode, "wal");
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
    raw(&dir.file()).execute_batch("PRAGMA user_version = 3").unwrap();
    assert!(matches!(EventLog::open(&dir.file()), Err(LogError::UnsupportedLayout { found: 3, supported: 2 })));
    let version: i64 = raw(&dir.file()).query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
    assert_eq!(version, 3, "the refusal left the file's own version alone");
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
