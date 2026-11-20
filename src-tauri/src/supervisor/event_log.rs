//! The supervisor's event log (ADR 0006): every session's events, appended in order to one SQLite file that is
//! Dream Command's own (owner's decision of 2026-11-17: conversations are Dream Command's product, so their log is too).
//!
//! What it guarantees:
//! - Events are only added. Triggers refuse `UPDATE` and `DELETE`. That stops a mistake and a casual edit; it does not
//!   stop someone who opens the file and drops the triggers, and it is not tamper-evident. The hash-chained audit log
//!   (ADR 0015) is the record that answers to that.
//! - Each session is numbered 1, 2, 3 ... with no gap and no repeat. The number is given inside one write transaction,
//!   so two writers on the file cannot take the same one.
//! - An event is either whole or not there: a process killed in the middle of a write leaves the log as it was before it.
//! - A hole in a session's numbers, or a row that is not an event, is reported as damage (`damaged_sessions` names the
//!   sessions with a hole; reading such a session fails) and nothing is added after it. It is never skipped over and
//!   handed back as though it were whole. Damage to one session does not make the others unreadable.
//! - A file written by a newer layout is refused and left alone.
//!
//! The log does not know what may follow what; that is `protocol::replay`'s rule, which the supervisor applies before it appends.

use std::fmt;
use std::path::Path;
use std::time::Duration;

use rusqlite::{params, Connection, TransactionBehavior};

use super::protocol::{Event, EventKind, PROTOCOL_VERSION};

/// The layout of the file, kept in SQLite's `user_version`. A file with a higher number is not ours to write to.
const LAYOUT_VERSION: i64 = 1;
/// How long a writer waits for another writer to finish before it gives up.
const BUSY_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LogError {
    Io(String),
    Sql(String),
    InvalidSession(String),
    Corrupt { session_id: String, seq: Option<u64>, why: String },
    UnsupportedLayout { found: i64, supported: i64 },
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
        }
    }
}

fn sql(e: rusqlite::Error) -> LogError {
    LogError::Sql(e.to_string())
}

pub struct EventLog {
    conn: Connection,
}

impl EventLog {
    /// Opens the log at `path`, making the file and its folders when they are not there.
    pub fn open(path: &Path) -> Result<EventLog, LogError> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent).map_err(|e| LogError::Io(e.to_string()))?;
            }
        }
        let conn = Connection::open(path).map_err(sql)?;
        conn.busy_timeout(BUSY_TIMEOUT).map_err(sql)?;
        // Read the layout before writing anything, so a file that is not ours (junk, or newer) is left as it was.
        let found: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0)).map_err(sql)?;
        if found > LAYOUT_VERSION {
            return Err(LogError::UnsupportedLayout { found, supported: LAYOUT_VERSION });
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
             PRAGMA user_version = {LAYOUT_VERSION};
             COMMIT;"
        ))
        .map_err(sql)?;
        // A committed event survives the machine losing power, not only the process dying.
        conn.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(())).map_err(sql)?;
        conn.execute_batch("PRAGMA synchronous = FULL").map_err(sql)?;
        Ok(EventLog { conn })
    }

    /// The sessions whose numbers are not exactly 1..n, in the order they began. Distinct numbers from 1 with a count
    /// equal to their highest are exactly 1..n, so one pass over the index answers it.
    pub fn damaged_sessions(&self) -> Result<Vec<String>, LogError> {
        let mut stmt = self.conn.prepare("SELECT session_id FROM events GROUP BY session_id HAVING count(*) != max(seq) ORDER BY min(id)").map_err(sql)?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0)).map_err(sql)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(sql)
    }

    fn check_session(conn: &Connection, session_id: &str) -> Result<u64, LogError> {
        let (count, max): (i64, Option<i64>) =
            conn.query_row("SELECT count(*), max(seq) FROM events WHERE session_id = ?1", params![session_id], |r| Ok((r.get(0)?, r.get(1)?))).map_err(sql)?;
        let max = max.unwrap_or(0);
        if count != max {
            return Err(LogError::Corrupt { session_id: session_id.to_string(), seq: None, why: "a number is missing from the session's events".to_string() });
        }
        Ok(max as u64)
    }

    /// Adds one event to a session and returns it with the number it was given.
    pub fn append(&mut self, session_id: &str, at_ms: u64, kind: &EventKind) -> Result<Event, LogError> {
        if session_id.is_empty() {
            return Err(LogError::InvalidSession("empty".to_string()));
        }
        let kind_json = serde_json::to_string(kind).map_err(|e| LogError::Sql(e.to_string()))?;
        // IMMEDIATE takes the write lock now, so the last number read below is still the last when the next is written.
        let tx = self.conn.transaction_with_behavior(TransactionBehavior::Immediate).map_err(sql)?;
        let last = Self::check_session(&tx, session_id)?;
        let seq = last + 1;
        tx.execute(
            "INSERT INTO events (session_id, seq, v, at_ms, kind_json) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![session_id, seq as i64, PROTOCOL_VERSION as i64, at_ms as i64, kind_json],
        )
        .map_err(sql)?;
        tx.commit().map_err(sql)?;
        Ok(Event { v: PROTOCOL_VERSION, session_id: session_id.to_string(), seq, at_ms, kind: kind.clone() })
    }

    /// A session's events with a number above `after_seq`, oldest first. A session the log never saw has none.
    pub fn read(&self, session_id: &str, after_seq: u64) -> Result<Vec<Event>, LogError> {
        Self::check_session(&self.conn, session_id)?;
        let mut stmt = self
            .conn
            .prepare("SELECT seq, v, at_ms, kind_json FROM events WHERE session_id = ?1 AND seq > ?2 ORDER BY seq")
            .map_err(sql)?;
        let rows = stmt
            .query_map(params![session_id, after_seq as i64], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?, r.get::<_, String>(3)?)))
            .map_err(sql)?;
        let mut events = Vec::new();
        for row in rows {
            let (seq, v, at_ms, kind_json) = row.map_err(sql)?;
            let kind: EventKind = serde_json::from_str(&kind_json)
                .map_err(|e| LogError::Corrupt { session_id: session_id.to_string(), seq: Some(seq as u64), why: format!("the stored event does not read: {e}") })?;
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
}
