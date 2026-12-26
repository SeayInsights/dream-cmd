//! The supervisor's event log (ADR 0006): every session's events, appended in order to one SQLite file that is
//! Dream Command's own (owner's decision of 2026-11-17: conversations are Dream Command's product, so their log is too).
//!
//! What it guarantees:
//! - Events are only added. Triggers refuse `UPDATE`, `DELETE`, and an `INSERT` (plain or `OR REPLACE`) whose number is
//!   not the next one of its session. That stops a mistake and a casual edit, from any connection to the file; it does not
//!   stop someone who opens the file and drops the triggers, and it is not tamper-evident. The hash-chained audit log
//!   (ADR 0015) is the record that answers to that.
//! - Each session is numbered 1, 2, 3 ... with no gap and no repeat. The number is given inside one write transaction,
//!   so two writers on the file cannot take the same one, and a writer that last saw the session at number N can say so
//!   (`append_after`): if another writer has added to it since, the append is refused as a conflict and nothing is written.
//! - An event is either whole or not there: a process killed in the middle of a write leaves the log as it was before it.
//! - A hole in a session's numbers, a row that is not an event, and an event written by another protocol version are
//!   reported as damage and never skipped over and handed back as though whole. `damaged_sessions` names the sessions with
//!   a hole; reading such a session fails; the first append to it by a handle refuses. Damage to one session does not make
//!   the others unreadable. A hole made after a handle has appended to the session is found by the next read and by the
//!   next open, not by that handle's appends (it checks a session once, then relies on the triggers).
//! - A file that is not this log (it has tables of its own) or that a newer layout wrote is refused and left as it was.
//!
//! The log does not know what may follow what; that is `protocol::replay`'s rule, which the supervisor applies before it appends.

use std::collections::HashSet;
use std::fmt;
use std::path::Path;
use std::time::Duration;

use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use serde::Serialize;

use super::protocol::{Event, EventKind, PROTOCOL_VERSION};

/// Exclusive process lock on a session log directory (`<log>.lock`), held for the lifetime of a supervisor.
pub struct LogLock {
    _file: std::fs::File,
}

/// The layout of the file, kept in SQLite's `user_version`. A file with a higher number is not ours to write to.
const LAYOUT_VERSION: i64 = 2;
/// How long a writer waits for another writer to finish before it gives up.
const BUSY_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LogError {
    Io(String),
    Sql(String),
    InvalidSession(String),
    Corrupt { session_id: String, seq: Option<u64>, why: String },
    UnsupportedLayout { found: i64, supported: i64 },
    /// The file is a database with tables of its own, not this log.
    NotALog(String),
    /// The session was not where the writer last saw it: another writer has added to it.
    Conflict { session_id: String, expected: u64, found: u64 },
    InvalidThread(String),
    ThreadNotFound(String),
    SessionNotFound(String),
    WorkspaceMismatch,
    AlreadyAttached(String),
}

impl fmt::Display for LogError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LogError::Io(why) => write!(f, "the session log could not be reached: {why}"),
            LogError::Sql(why) => write!(f, "the session log could not be used: {why}"),
            LogError::InvalidSession(why) => write!(f, "not a session name: {why}"),
            LogError::Corrupt { session_id, seq, why } => match seq {
                Some(seq) => write!(f, "session {session_id}, event {seq}: {why}"),
                None => write!(f, "session {session_id}: {why}"),
            },
            LogError::UnsupportedLayout { found, supported } => {
                write!(f, "the session log was written by a newer layout ({found}); this version reads layout {supported}")
            }
            LogError::NotALog(why) => write!(f, "this file is not a session log: {why}"),
            LogError::Conflict { session_id, expected, found } => {
                write!(f, "session {session_id} was at event {expected} and is now at {found}: another writer added to it")
            }
            LogError::InvalidThread(why) => write!(f, "invalid conversation thread: {why}"),
            LogError::ThreadNotFound(id) => write!(f, "conversation thread {id} was not found in this workspace"),
            LogError::SessionNotFound(id) => write!(f, "session {id} has no valid start event"),
            LogError::WorkspaceMismatch => write!(f, "the conversation and session must belong to this workspace"),
            LogError::AlreadyAttached(id) => write!(f, "session {id} already belongs to a conversation"),
        }
    }
}

fn sql(e: rusqlite::Error) -> LogError {
    LogError::Sql(e.to_string())
}

pub struct EventLog {
    conn: Connection,
    /// Sessions this handle has checked for holes (once, the first time it appended to them).
    whole: HashSet<String>,
}

/// Metadata only. Message content remains in `events`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Thread {
    pub thread_id: String,
    pub title: String,
    pub workspace_cwd: String,
    pub created_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ThreadEvent {
    pub id: u64,
    pub event: Event,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ThreadMember {
    pub session_id: String,
    pub attached_after_event_id: u64,
}

fn canonical_workspace(path: &Path) -> Result<String, LogError> {
    let path = std::fs::canonicalize(path).map_err(|e| LogError::Io(e.to_string()))?;
    if !path.is_dir() {
        return Err(LogError::InvalidThread("workspace is not a folder".to_string()));
    }
    Ok(path.to_string_lossy().into_owned())
}

impl EventLog {
    /// Acquires an exclusive non-blocking lock beside `log_path` so a second supervisor cannot run on the same log.
    pub fn lock_exclusive(log_path: &Path) -> Result<LogLock, LogError> {
        if let Some(parent) = log_path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent).map_err(|e| LogError::Io(e.to_string()))?;
            }
        }
        let lock_path = log_path.with_extension("db.lock");
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&lock_path)
            .map_err(|e| LogError::Io(e.to_string()))?;
        match file.try_lock() {
            Ok(()) => Ok(LogLock { _file: file }),
            Err(std::fs::TryLockError::WouldBlock) => Err(LogError::Io(
                "another Dream Command supervisor is already using this session log".to_string(),
            )),
            Err(std::fs::TryLockError::Error(e)) => Err(LogError::Io(e.to_string())),
        }
    }

    /// Opens the log at `path`, making the file and its folders when they are not there.
    pub fn open(path: &Path) -> Result<EventLog, LogError> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent).map_err(|e| LogError::Io(e.to_string()))?;
            }
        }
        let conn = Connection::open(path).map_err(sql)?;
        conn.busy_timeout(BUSY_TIMEOUT).map_err(sql)?;
        // Read before writing anything, so a file that is not ours (junk, foreign, or newer) is left as it was.
        // One statement, so the two answers are of one moment: another copy of the app creating the log at the same time
        // must not be seen half made and taken for a foreign file.
        let (found, objects, application): (i64, i64, i64) = conn
            .query_row(
                "SELECT u.user_version, (SELECT count(*) FROM sqlite_master), a.application_id FROM pragma_user_version AS u, pragma_application_id AS a",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .map_err(sql)?;
        // The agents file is layout 1 as well (ADR 0021); it carries a mark of its own, and a log must not be made in it.
        if application == crate::agents::APPLICATION_ID {
            return Err(LogError::NotALog("it is the agents file".to_string()));
        }
        // and so is the hand-offs file (ADR 0022).
        if application == crate::handoffs::APPLICATION_ID {
            return Err(LogError::NotALog("it is the hand-offs file".to_string()));
        }
        if found > LAYOUT_VERSION {
            return Err(LogError::UnsupportedLayout { found, supported: LAYOUT_VERSION });
        }
        if found == 0 {
            if objects > 0 {
                return Err(LogError::NotALog(format!("it already holds {objects} table, index or trigger definitions and no layout number, so it was made by something else")));
            }
        }
        conn.execute_batch(&format!(
            "BEGIN IMMEDIATE;
             CREATE TABLE IF NOT EXISTS events (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 session_id TEXT NOT NULL CHECK (length(session_id) > 0),
                 seq INTEGER NOT NULL CHECK (seq >= 1),
                 v INTEGER NOT NULL,
                 at_ms INTEGER NOT NULL,
                 kind_json TEXT NOT NULL,
                 UNIQUE (session_id, seq)
             );
             CREATE TRIGGER IF NOT EXISTS events_no_update BEFORE UPDATE ON events
                 BEGIN SELECT RAISE(ABORT, 'events is append-only: an event is never changed'); END;
             CREATE TRIGGER IF NOT EXISTS events_no_delete BEFORE DELETE ON events
                 BEGIN SELECT RAISE(ABORT, 'events is append-only: an event is never removed'); END;
             CREATE TRIGGER IF NOT EXISTS events_next_number BEFORE INSERT ON events
                 WHEN NEW.seq != coalesce((SELECT max(seq) FROM events WHERE session_id = NEW.session_id), 0) + 1
                 BEGIN SELECT RAISE(ABORT, 'events is append-only: an event is added as the next number of its session or not at all'); END;
             CREATE TABLE IF NOT EXISTS threads (
                 thread_id TEXT PRIMARY KEY NOT NULL CHECK (length(thread_id) > 0),
                 title TEXT NOT NULL CHECK (length(title) > 0),
                 workspace_cwd TEXT NOT NULL CHECK (length(workspace_cwd) > 0),
                 created_ms INTEGER NOT NULL CHECK (created_ms >= 0)
             );
             CREATE INDEX IF NOT EXISTS threads_by_workspace ON threads (workspace_cwd, created_ms, thread_id);
             CREATE TABLE IF NOT EXISTS thread_sessions (
                 session_id TEXT PRIMARY KEY NOT NULL,
                 thread_id TEXT NOT NULL REFERENCES threads(thread_id),
                 attached_after_event_id INTEGER NOT NULL CHECK (attached_after_event_id >= 0)
             );
             CREATE INDEX IF NOT EXISTS thread_sessions_by_thread ON thread_sessions (thread_id);
             PRAGMA user_version = {LAYOUT_VERSION};
             COMMIT;"
        ))
        .map_err(sql)?;
        // A committed event survives the machine losing power, not only the process dying.
        conn.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(())).map_err(sql)?;
        conn.execute_batch("PRAGMA synchronous = FULL").map_err(sql)?;
        Ok(EventLog { conn, whole: HashSet::new() })
    }

    /// The journal mode and synchronous level this handle writes with, so that a claim about durability can be tested:
    /// `("wal", 2)` is write-ahead logging with every commit synced to disk.
    pub fn durability(&self) -> Result<(String, i64), LogError> {
        let mode: String = self.conn.query_row("PRAGMA journal_mode", [], |r| r.get(0)).map_err(sql)?;
        let sync: i64 = self.conn.query_row("PRAGMA synchronous", [], |r| r.get(0)).map_err(sql)?;
        Ok((mode, sync))
    }

    /// The sessions whose numbers are not exactly 1..n, in the order they began. Distinct numbers from 1 with a count
    /// equal to their highest are exactly 1..n, so one pass over the index answers it.
    pub fn damaged_sessions(&self) -> Result<Vec<String>, LogError> {
        let mut stmt = self.conn.prepare("SELECT session_id FROM events GROUP BY session_id HAVING count(*) != max(seq) ORDER BY min(id)").map_err(sql)?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0)).map_err(sql)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(sql)
    }

    /// Adds one event to a session, as the next number it has, and returns it.
    pub fn append(&mut self, session_id: &str, at_ms: u64, kind: &EventKind) -> Result<Event, LogError> {
        self.append_inner(session_id, None, at_ms, kind)
    }

    /// Adds one event only if the session's last number is still `expected_last` (0 for a session that does not exist
    /// yet). If another writer has added to it since, nothing is written and the answer is `Conflict`: a writer that
    /// keeps its own picture of a session cannot corrupt it by acting on a stale one.
    pub fn append_after(&mut self, session_id: &str, expected_last: u64, at_ms: u64, kind: &EventKind) -> Result<Event, LogError> {
        self.append_inner(session_id, Some(expected_last), at_ms, kind)
    }

    fn append_inner(&mut self, session_id: &str, expected_last: Option<u64>, at_ms: u64, kind: &EventKind) -> Result<Event, LogError> {
        if session_id.is_empty() {
            return Err(LogError::InvalidSession("empty".to_string()));
        }
        let kind_json = serde_json::to_string(kind).map_err(|e| LogError::Sql(e.to_string()))?;
        // IMMEDIATE takes the write lock now, so the last number read below is still the last when the next is written.
        let tx = self.conn.transaction_with_behavior(TransactionBehavior::Immediate).map_err(sql)?;
        let (count, last): (i64, Option<i64>) = if self.whole.contains(session_id) {
            // already checked by this handle: the last number is one lookup in the index, however long the session is
            (-1, tx.query_row("SELECT max(seq) FROM events WHERE session_id = ?1", params![session_id], |r| r.get(0)).map_err(sql)?)
        } else {
            tx.query_row("SELECT count(*), max(seq) FROM events WHERE session_id = ?1", params![session_id], |r| Ok((r.get(0)?, r.get(1)?))).map_err(sql)?
        };
        let last = last.unwrap_or(0) as u64;
        if count >= 0 && count as u64 != last {
            return Err(LogError::Corrupt { session_id: session_id.to_string(), seq: None, why: "a number is missing from the session's events".to_string() });
        }
        if let Some(expected) = expected_last {
            if expected != last {
                return Err(LogError::Conflict { session_id: session_id.to_string(), expected, found: last });
            }
        }
        let seq = last + 1;
        tx.execute(
            "INSERT INTO events (session_id, seq, v, at_ms, kind_json) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![session_id, seq as i64, PROTOCOL_VERSION as i64, at_ms as i64, kind_json],
        )
        .map_err(sql)?;
        tx.commit().map_err(sql)?;
        self.whole.insert(session_id.to_string());
        Ok(Event { v: PROTOCOL_VERSION, session_id: session_id.to_string(), seq, at_ms, kind: kind.clone() })
    }

    /// A session's events with a number above `after_seq`, oldest first. A session the log never saw has none. What is
    /// returned must be numbered `after_seq + 1`, `+ 2` ... with no gap, and each row must be an event this version can
    /// read; anything else is damage and an error, never a shorter list.
    pub fn read(&self, session_id: &str, after_seq: u64) -> Result<Vec<Event>, LogError> {
        let mut stmt = self
            .conn
            .prepare("SELECT seq, v, at_ms, kind_json FROM events WHERE session_id = ?1 AND seq > ?2 ORDER BY seq")
            .map_err(sql)?;
        let rows = stmt
            .query_map(params![session_id, after_seq as i64], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?, r.get::<_, String>(3)?)))
            .map_err(sql)?;
        let corrupt = |seq: i64, why: String| LogError::Corrupt { session_id: session_id.to_string(), seq: Some(seq as u64), why };
        let mut events = Vec::new();
        let mut expected = after_seq + 1;
        for row in rows {
            let (seq, v, at_ms, kind_json) = row.map_err(sql)?;
            if seq as u64 != expected {
                return Err(corrupt(seq, format!("a number is missing before this event (expected {expected})")));
            }
            expected += 1;
            if v != i64::from(PROTOCOL_VERSION) {
                return Err(corrupt(seq, format!("written by protocol version {v}; this reads version {PROTOCOL_VERSION}")));
            }
            let kind: EventKind = serde_json::from_str(&kind_json).map_err(|e| corrupt(seq, format!("the stored event does not read: {e}")))?;
            events.push(Event { v: v as u32, session_id: session_id.to_string(), seq: seq as u64, at_ms: at_ms as u64, kind });
        }
        Ok(events)
    }

    /// Every session the log holds, in the order each one began.
    pub fn sessions(&self) -> Result<Vec<String>, LogError> {
        let mut stmt = self.conn.prepare("SELECT session_id FROM events GROUP BY session_id ORDER BY min(id)").map_err(sql)?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0)).map_err(sql)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(sql)
    }

    /// Creates an empty conversation in an existing workspace. IDs are supplied by the caller so a retried UI
    /// request can keep its identity; a duplicate ID is refused by the primary key.
    pub fn create_thread(&mut self, thread_id: &str, title: &str, workspace: &Path, created_ms: u64) -> Result<Thread, LogError> {
        if thread_id.trim().is_empty() || thread_id.len() > 128 || title.trim().is_empty() || title.chars().count() > 200 || created_ms > i64::MAX as u64 {
            return Err(LogError::InvalidThread("id, title and creation time must be valid".to_string()));
        }
        let thread = Thread {
            thread_id: thread_id.to_string(),
            title: title.trim().to_string(),
            workspace_cwd: canonical_workspace(workspace)?,
            created_ms,
        };
        self.conn.execute(
            "INSERT INTO threads (thread_id, title, workspace_cwd, created_ms) VALUES (?1, ?2, ?3, ?4)",
            params![thread.thread_id, thread.title, thread.workspace_cwd, created_ms as i64],
        ).map_err(sql)?;
        Ok(thread)
    }

    /// The newest conversations for one folder. A caller cannot enumerate another folder by guessing IDs.
    pub fn list_threads(&self, workspace: &Path, limit: usize) -> Result<Vec<Thread>, LogError> {
        let cwd = canonical_workspace(workspace)?;
        let mut stmt = self.conn.prepare(
            "SELECT thread_id, title, workspace_cwd, created_ms FROM threads WHERE workspace_cwd = ?1 ORDER BY created_ms DESC, thread_id DESC LIMIT ?2"
        ).map_err(sql)?;
        let rows = stmt.query_map(params![cwd, limit.min(200) as i64], |r| {
            Ok(Thread { thread_id: r.get(0)?, title: r.get(1)?, workspace_cwd: r.get(2)?, created_ms: r.get::<_, i64>(3)? as u64 })
        }).map_err(sql)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(sql)
    }

    /// Removes one conversation in this folder. Membership rows go with it. Session events stay:
    /// the log is append-only, and the sessions remain in the individual session list.
    pub fn delete_thread(&mut self, thread_id: &str, workspace: &Path) -> Result<(), LogError> {
        let cwd = canonical_workspace(workspace)?;
        let tx = self.conn.transaction_with_behavior(TransactionBehavior::Immediate).map_err(sql)?;
        let thread_cwd: Option<String> = tx.query_row(
            "SELECT workspace_cwd FROM threads WHERE thread_id = ?1", params![thread_id], |r| r.get(0)
        ).optional().map_err(sql)?;
        let thread_cwd = thread_cwd.ok_or_else(|| LogError::ThreadNotFound(thread_id.to_string()))?;
        if thread_cwd != cwd {
            return Err(LogError::WorkspaceMismatch);
        }
        tx.execute("DELETE FROM thread_sessions WHERE thread_id = ?1", params![thread_id]).map_err(sql)?;
        tx.execute("DELETE FROM threads WHERE thread_id = ?1", params![thread_id]).map_err(sql)?;
        tx.commit().map_err(sql)?;
        Ok(())
    }

    /// Attaches a started supervisor session from this folder. The event boundary and unique membership are committed
    /// together while holding SQLite's writer lock, so concurrent app instances cannot move a session into two threads.
    pub fn attach_session(&mut self, thread_id: &str, session_id: &str, workspace: &Path) -> Result<u64, LogError> {
        let cwd = canonical_workspace(workspace)?;
        let tx = self.conn.transaction_with_behavior(TransactionBehavior::Immediate).map_err(sql)?;
        let thread_cwd: Option<String> = tx.query_row(
            "SELECT workspace_cwd FROM threads WHERE thread_id = ?1", params![thread_id], |r| r.get(0)
        ).optional().map_err(sql)?;
        let thread_cwd = thread_cwd.ok_or_else(|| LogError::ThreadNotFound(thread_id.to_string()))?;
        if thread_cwd != cwd {
            return Err(LogError::WorkspaceMismatch);
        }
        let started: Option<(i64, String)> = tx.query_row(
            "SELECT seq, kind_json FROM events WHERE session_id = ?1 ORDER BY seq LIMIT 1",
            params![session_id], |r| Ok((r.get(0)?, r.get(1)?))
        ).optional().map_err(sql)?;
        let (seq, json) = started.ok_or_else(|| LogError::SessionNotFound(session_id.to_string()))?;
        let kind: EventKind = serde_json::from_str(&json).map_err(|e| LogError::Corrupt {
            session_id: session_id.to_string(), seq: Some(seq as u64), why: e.to_string()
        })?;
        let EventKind::SessionStarted { cwd: session_cwd, .. } = kind else {
            return Err(LogError::SessionNotFound(session_id.to_string()));
        };
        let session_path = canonical_workspace(Path::new(&session_cwd))?;
        // A builder session works in this project's detached worktree. That folder is still this workspace.
        if seq != 1 || (session_path != cwd && !crate::session_room::is_editing_worktree(Path::new(&session_path), Path::new(&cwd))) {
            return Err(LogError::WorkspaceMismatch);
        }
        let existing: Option<String> = tx.query_row(
            "SELECT thread_id FROM thread_sessions WHERE session_id = ?1", params![session_id], |r| r.get(0)
        ).optional().map_err(sql)?;
        if existing.is_some() {
            return Err(LogError::AlreadyAttached(session_id.to_string()));
        }
        let boundary: i64 = tx.query_row("SELECT coalesce(max(id), 0) FROM events", [], |r| r.get(0)).map_err(sql)?;
        tx.execute(
            "INSERT INTO thread_sessions (session_id, thread_id, attached_after_event_id) VALUES (?1, ?2, ?3)",
            params![session_id, thread_id, boundary]
        ).map_err(sql)?;
        tx.commit().map_err(sql)?;
        Ok(boundary as u64)
    }

    /// Membership is separate from message content so even a participant that has not sent a turn is visible.
    pub fn thread_members(&self, thread_id: &str, workspace: &Path, after_session_id: Option<&str>, limit: usize) -> Result<Vec<ThreadMember>, LogError> {
        let cwd = canonical_workspace(workspace)?;
        let thread_cwd: Option<String> = self.conn.query_row(
            "SELECT workspace_cwd FROM threads WHERE thread_id = ?1", params![thread_id], |r| r.get(0)
        ).optional().map_err(sql)?;
        match thread_cwd {
            None => return Err(LogError::ThreadNotFound(thread_id.to_string())),
            Some(value) if value != cwd => return Err(LogError::WorkspaceMismatch),
            _ => {}
        }
        let mut stmt = self.conn.prepare(
            "SELECT session_id, attached_after_event_id FROM thread_sessions WHERE thread_id = ?1 AND session_id > ?2 ORDER BY session_id LIMIT ?3"
        ).map_err(sql)?;
        let rows = stmt.query_map(params![thread_id, after_session_id.unwrap_or(""), limit.min(200) as i64], |r| {
            Ok(ThreadMember { session_id: r.get(0)?, attached_after_event_id: r.get::<_, i64>(1)? as u64 })
        }).map_err(sql)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(sql)
    }

    /// The single conversation this session explicitly joined, if any. Hand-off attribution uses
    /// this membership; a shared folder or agent name alone cannot establish a thread link.
    pub fn thread_of_session(&self, session_id: &str) -> Result<Option<(String, String)>, LogError> {
        self.conn.query_row(
            "SELECT t.thread_id, t.workspace_cwd FROM thread_sessions AS m JOIN threads AS t ON t.thread_id = m.thread_id WHERE m.session_id = ?1",
            [session_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        ).optional().map_err(sql)
    }

    /// Reads a bounded page of the actual event rows, in their commit order. The caller's workspace is checked for
    /// every read, rather than trusting a thread ID supplied by the webview.
    pub fn read_thread(&self, thread_id: &str, workspace: &Path, after_id: u64, limit: usize) -> Result<Vec<ThreadEvent>, LogError> {
        self.thread_page(thread_id, workspace, after_id, limit, false)
    }

    /// The newest page, or the page immediately older than `before_id`. Results still arrive oldest first for display.
    pub fn read_thread_before(&self, thread_id: &str, workspace: &Path, before_id: Option<u64>, limit: usize) -> Result<Vec<ThreadEvent>, LogError> {
        self.thread_page(thread_id, workspace, before_id.unwrap_or(i64::MAX as u64), limit, true)
    }

    fn thread_page(&self, thread_id: &str, workspace: &Path, cursor: u64, limit: usize, newest: bool) -> Result<Vec<ThreadEvent>, LogError> {
        let cwd = canonical_workspace(workspace)?;
        let thread_cwd: Option<String> = self.conn.query_row(
            "SELECT workspace_cwd FROM threads WHERE thread_id = ?1", params![thread_id], |r| r.get(0)
        ).optional().map_err(sql)?;
        match thread_cwd {
            None => return Err(LogError::ThreadNotFound(thread_id.to_string())),
            Some(value) if value != cwd => return Err(LogError::WorkspaceMismatch),
            _ => {}
        }
        let query = if newest {
            "SELECT e.id, e.session_id, e.seq, e.v, e.at_ms, e.kind_json FROM events e \
             JOIN thread_sessions m ON m.session_id = e.session_id \
             WHERE m.thread_id = ?1 AND e.id > m.attached_after_event_id AND e.id < ?2 \
             ORDER BY e.id DESC LIMIT ?3"
        } else {
            "SELECT e.id, e.session_id, e.seq, e.v, e.at_ms, e.kind_json FROM events e \
             JOIN thread_sessions m ON m.session_id = e.session_id \
             WHERE m.thread_id = ?1 AND e.id > m.attached_after_event_id AND e.id > ?2 \
             ORDER BY e.id LIMIT ?3"
        };
        let mut stmt = self.conn.prepare(query).map_err(sql)?;
        let rows = stmt.query_map(params![thread_id, cursor.min(i64::MAX as u64) as i64, limit.min(200) as i64], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?, r.get::<_, i64>(3)?, r.get::<_, i64>(4)?, r.get::<_, String>(5)?))
        }).map_err(sql)?;
        let mut out = Vec::new();
        for row in rows {
            let (id, session_id, seq, v, at_ms, json) = row.map_err(sql)?;
            let corrupt = |why: String| LogError::Corrupt { session_id: session_id.clone(), seq: Some(seq as u64), why };
            if v != i64::from(PROTOCOL_VERSION) || id < 1 || seq < 1 || at_ms < 0 {
                return Err(corrupt("invalid event number, time or protocol version".to_string()));
            }
            let kind = serde_json::from_str(&json).map_err(|e| corrupt(format!("the stored event does not read: {e}")))?;
            out.push(ThreadEvent { id: id as u64, event: Event { v: v as u32, session_id, seq: seq as u64, at_ms: at_ms as u64, kind } });
        }
        if newest { out.reverse(); }
        Ok(out)
    }
}

#[cfg(test)]
mod lock_tests {
    use super::*;

    #[test]
    fn second_supervisor_on_same_log_is_refused_until_first_drops() {
        let dir = std::env::temp_dir().join(format!("dc_lock_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let log_path = dir.join("sessions.db");
        let first = EventLog::lock_exclusive(&log_path).expect("first lock succeeds");
        let err = EventLog::lock_exclusive(&log_path).err().expect("second lock must fail");
        assert!(err.to_string().contains("another Dream Command supervisor"), "{err}");
        drop(first);
        let _reacquired = EventLog::lock_exclusive(&log_path).expect("lock succeeds after drop");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
