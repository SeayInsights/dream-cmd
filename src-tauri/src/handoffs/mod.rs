//! Hand-offs between agents (ADR 0022): a task one agent gives another that answers to it, and the reply, kept in
//! `handoffs.db`, a SQLite file of Dream Command's own.
//!
//! The file is neither the session log nor `agents.db`. It is told from both by its mark (`application_id`), read together
//! with the layout number before anything is written, so a file made by something else, the other two files of Dream Command
//! included, is left as it was. This module does not import `supervisor`: the supervisor side calls it, not the other way.
//!
//! Which agent may hand work to which is a rule of the agents file (ADR 0021): the sender must be the orchestrator of the
//! target, in the same project. The two files are separate, so the caller passes the two agent records it has just read and
//! `send` checks them against each other; it cannot hold both files in one transaction.

use std::fmt;
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior};

use crate::agents::Agent;

pub mod access;
pub mod delivery;
pub mod mcp;
pub mod roster;
pub mod server;
pub mod tools;

/// The layout of the file, kept in SQLite's `user_version`.
const LAYOUT_VERSION: i64 = 2;
/// What marks the file as this one, kept in SQLite's `application_id` ("DCHH").
pub const APPLICATION_ID: i64 = 0x4443_4848;
const BUSY_TIMEOUT: Duration = Duration::from_secs(10);
/// The longest a task may be, and the longest a reply, in bytes. A longer one is refused whole, never cut.
pub const MAX_TASK: usize = 16 * 1024;
pub const MAX_REPLY: usize = 64 * 1024;
/// The longest a reason for a failure may be, in bytes.
pub const MAX_REASON: usize = 1000;
/// How many hand-offs may be open (`sent` or `delivered`) for one target, and in one project.
pub const MAX_OPEN_PER_TARGET: i64 = 8;
pub const MAX_OPEN_PER_PROJECT: i64 = 32;
/// The reason kept on a hand-off the owner cancelled. A cancelled hand-off is a failed one with this reason, so the file's layout
/// and every reader of `failed` stay as they are, and the window tells the two apart by it.
pub const CANCELLED: &str = "cancelled by the owner";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HandoffError {
    Io(String),
    Sql(String),
    /// The file was written by a newer layout.
    UnsupportedLayout { found: i64, supported: i64 },
    /// The file is a database with tables of its own, or carries another mark: not this one.
    NotAHandoffsFile(String),
    /// A text that is not allowed, and what is allowed.
    Invalid(String),
    /// There is no such hand-off, or it is not one this agent is a party to (the two are not told apart).
    NotFound(String),
    /// The sender is not the orchestrator of the target, or they are in different projects.
    NotAllowed(String),
    /// Too many hand-offs are open.
    TooMany(String),
    /// The hand-off is in a state that does not allow this.
    WrongState(String),
}

impl fmt::Display for HandoffError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            HandoffError::Io(why) => write!(f, "the hand-offs file could not be reached: {why}"),
            HandoffError::Sql(why) => write!(f, "the hand-offs file could not be used: {why}"),
            HandoffError::UnsupportedLayout { found, supported } => {
                write!(f, "the hand-offs file was written by a newer layout ({found}); this version reads layout {supported}")
            }
            HandoffError::NotAHandoffsFile(why) => write!(f, "this file is not a hand-offs file: {why}"),
            HandoffError::Invalid(why) | HandoffError::NotAllowed(why) | HandoffError::TooMany(why) | HandoffError::WrongState(why) => write!(f, "{why}"),
            HandoffError::NotFound(id) => write!(f, "there is no hand-off {id:?} that this agent may read"),
        }
    }
}

fn sql(e: rusqlite::Error) -> HandoffError {
    HandoffError::Sql(e.to_string())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// Written; the target's session has not yet accepted the nudge.
    Sent,
    /// The target's session accepted the nudge.
    Delivered,
    /// The target answered. Ends it.
    Replied,
    /// It could not be done, and why. Ends it.
    Failed,
}

impl Status {
    fn as_str(self) -> &'static str {
        match self {
            Status::Sent => "sent",
            Status::Delivered => "delivered",
            Status::Replied => "replied",
            Status::Failed => "failed",
        }
    }

    fn parse(text: &str) -> Option<Status> {
        Some(match text {
            "sent" => Status::Sent,
            "delivered" => Status::Delivered,
            "replied" => Status::Replied,
            "failed" => Status::Failed,
            _ => return None,
        })
    }

    pub fn is_open(self) -> bool {
        matches!(self, Status::Sent | Status::Delivered)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Handoff {
    pub id: String,
    pub project: String,
    pub sender_id: String,
    pub target_id: String,
    pub task: String,
    pub status: Status,
    pub reply: Option<String>,
    pub failure: Option<String>,
    pub created_ms: i64,
    pub updated_ms: i64,
    /// The workspace conversation of the sending session, when it belonged to one.
    pub thread_id: Option<String>,
}

pub struct HandoffStore {
    conn: Connection,
}

const COLUMNS: &str = "id, project, sender_id, target_id, task, status, reply, failure, created_ms, updated_ms, thread_id";

fn row_handoff(r: &rusqlite::Row<'_>) -> rusqlite::Result<Handoff> {
    let status: String = r.get(5)?;
    Ok(Handoff {
        id: r.get(0)?,
        project: r.get(1)?,
        sender_id: r.get(2)?,
        target_id: r.get(3)?,
        task: r.get(4)?,
        status: Status::parse(&status).ok_or_else(|| rusqlite::Error::InvalidColumnType(5, "status".to_string(), rusqlite::types::Type::Text))?,
        reply: r.get(6)?,
        failure: r.get(7)?,
        created_ms: r.get(8)?,
        updated_ms: r.get(9)?,
        thread_id: r.get(10)?,
    })
}

fn load(conn: &Connection, id: &str) -> Result<Option<Handoff>, HandoffError> {
    conn.query_row(&format!("SELECT {COLUMNS} FROM handoffs WHERE id = ?1"), [id], row_handoff).optional().map_err(sql)
}

fn now_ms() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0)
}

/// A task or a reply: text, not empty, within its limit, with no control characters but a line break, a carriage return and a tab.
fn check_text(what: &str, text: &str, max: usize) -> Result<(), HandoffError> {
    if text.trim().is_empty() {
        return Err(HandoffError::Invalid(format!("a {what} cannot be empty")));
    }
    if text.len() > max {
        return Err(HandoffError::Invalid(format!("a {what} is at most {max} bytes; this one is {}: it is not cut, so shorten it", text.len())));
    }
    if text.chars().any(|c| c.is_control() && c != '\n' && c != '\r' && c != '\t') {
        return Err(HandoffError::Invalid(format!("a {what} is text: it may not hold control characters other than a line break and a tab")));
    }
    Ok(())
}

impl HandoffStore {
    /// Opens the file at `path`, making it and its folders when they are not there.
    pub fn open(path: &Path) -> Result<HandoffStore, HandoffError> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent).map_err(|e| HandoffError::Io(e.to_string()))?;
            }
        }
        let mut conn = Connection::open(path).map_err(sql)?;
        conn.busy_timeout(BUSY_TIMEOUT).map_err(sql)?;
        // Read before writing anything, in one statement, so a file that is not ours is left as it was and a file another
        // copy of the app is making at this moment is not taken for a foreign one.
        let (found, application, objects): (i64, i64, i64) = conn
            .query_row(
                "SELECT u.user_version, a.application_id, (SELECT count(*) FROM sqlite_master) FROM pragma_user_version AS u, pragma_application_id AS a",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .map_err(sql)?;
        if found > LAYOUT_VERSION && application == APPLICATION_ID {
            return Err(HandoffError::UnsupportedLayout { found, supported: LAYOUT_VERSION });
        }
        if application != APPLICATION_ID && (found != 0 || application != 0 || objects > 0) {
            return Err(HandoffError::NotAHandoffsFile(format!(
                "it holds {objects} table, index or trigger definitions, layout {found} and no mark of ours (application id {application}), so it was made by something else, the session log and the agents file included"
            )));
        }
        {
            let tx = Transaction::new(&mut conn, TransactionBehavior::Immediate).map_err(sql)?;
            if found == 1 && application == APPLICATION_ID {
                tx.execute_batch("ALTER TABLE handoffs ADD COLUMN thread_id TEXT;").map_err(sql)?;
            }
            tx.execute_batch(&format!(
                "CREATE TABLE IF NOT EXISTS handoffs (
                     id TEXT PRIMARY KEY CHECK (length(id) > 0),
                     project TEXT NOT NULL CHECK (length(project) > 0),
                     sender_id TEXT NOT NULL CHECK (length(sender_id) > 0),
                     target_id TEXT NOT NULL CHECK (length(target_id) > 0),
                     task TEXT NOT NULL CHECK (length(task) > 0),
                     status TEXT NOT NULL CHECK (status IN ('sent', 'delivered', 'replied', 'failed')),
                     reply TEXT,
                     failure TEXT,
                     sender_seen INTEGER NOT NULL DEFAULT 0 CHECK (sender_seen IN (0, 1)),
                     created_ms INTEGER NOT NULL,
                     updated_ms INTEGER NOT NULL,
                     thread_id TEXT
                 );
                 CREATE INDEX IF NOT EXISTS handoffs_target_status ON handoffs (target_id, status);
                 CREATE INDEX IF NOT EXISTS handoffs_sender ON handoffs (sender_id);
                 CREATE INDEX IF NOT EXISTS handoffs_thread ON handoffs (thread_id);
                 PRAGMA application_id = {APPLICATION_ID};
                 PRAGMA user_version = {LAYOUT_VERSION};"
            ))
            .map_err(sql)?;
            tx.commit().map_err(sql)?;
        }
        conn.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(())).map_err(sql)?;
        conn.execute_batch("PRAGMA synchronous = FULL").map_err(sql)?;
        Ok(HandoffStore { conn })
    }

    /// The journal mode and the synchronous level of this handle, so that a claim about durability can be tested:
    /// `("wal", 2)` is write-ahead logging with every commit synced to disk.
    pub fn settings(&self) -> Result<(String, i64), HandoffError> {
        let mode: String = self.conn.query_row("PRAGMA journal_mode", [], |r| r.get(0)).map_err(sql)?;
        let synchronous: i64 = self.conn.query_row("PRAGMA synchronous", [], |r| r.get(0)).map_err(sql)?;
        Ok((mode, synchronous))
    }

    /// An id no other hand-off has had: the time in nanoseconds, the process and a count that every handle of this process shares, so
    /// that two handles to the file opened by two threads at the same instant cannot make the same one (a count of each handle's own
    /// did, in a test of sixteen writers).
    fn new_id(&self) -> String {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        format!("h{nanos:x}-{:x}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::SeqCst))
    }

    /// Writes a task from `sender` to `target`. The sender must be the orchestrator of the target, in the same project; the
    /// text must be allowed; and the target and the project must have room. The room is counted and the row written in one
    /// write transaction, so two writers cannot each take the last place.
    pub fn send(&mut self, sender: &Agent, target: &Agent, task: &str) -> Result<Handoff, HandoffError> {
        self.send_in_thread(sender, target, task, None)
    }

    /// A hand-off may carry only the explicit conversation membership of the sending session.
    pub fn send_in_thread(&mut self, sender: &Agent, target: &Agent, task: &str, thread_id: Option<&str>) -> Result<Handoff, HandoffError> {
        if sender.id == target.id {
            return Err(HandoffError::NotAllowed(format!("agent {:?} cannot hand work to itself", sender.name)));
        }
        if sender.project != target.project {
            return Err(HandoffError::NotAllowed(format!("{:?} is in another project than {:?}: work is handed to an agent of the same project", target.name, sender.name)));
        }
        if target.orchestrator_id.as_deref() != Some(sender.id.as_str()) {
            return Err(HandoffError::NotAllowed(format!("{:?} does not answer to {:?}: work is handed only to an agent that answers to the sender", target.name, sender.name)));
        }
        check_text("task", task, MAX_TASK)?;
        if thread_id.is_some_and(|id| id.is_empty() || id.len() > 128 || id.chars().any(char::is_control)) {
            return Err(HandoffError::Invalid("a conversation id is 1 to 128 bytes of text without control characters".to_string()));
        }
        let id = self.new_id();
        let at = now_ms();
        let tx = Transaction::new(&mut self.conn, TransactionBehavior::Immediate).map_err(sql)?;
        let open_target: i64 = tx.query_row("SELECT count(*) FROM handoffs WHERE target_id = ?1 AND status IN ('sent', 'delivered')", [&target.id], |r| r.get(0)).map_err(sql)?;
        if open_target >= MAX_OPEN_PER_TARGET {
            return Err(HandoffError::TooMany(format!("{:?} already has {open_target} open hand-offs (at most {MAX_OPEN_PER_TARGET}): wait for it to answer", target.name)));
        }
        let open_project: i64 = tx.query_row("SELECT count(*) FROM handoffs WHERE project = ?1 AND status IN ('sent', 'delivered')", [&target.project], |r| r.get(0)).map_err(sql)?;
        if open_project >= MAX_OPEN_PER_PROJECT {
            return Err(HandoffError::TooMany(format!("the project already has {open_project} open hand-offs (at most {MAX_OPEN_PER_PROJECT}): wait for some to answer")));
        }
        tx.execute(
            "INSERT INTO handoffs (id, project, sender_id, target_id, task, status, reply, failure, created_ms, updated_ms, thread_id) VALUES (?1, ?2, ?3, ?4, ?5, 'sent', NULL, NULL, ?6, ?6, ?7)",
            rusqlite::params![id, target.project, sender.id, target.id, task, at, thread_id],
        )
        .map_err(sql)?;
        tx.commit().map_err(sql)?;
        Ok(Handoff { id, project: target.project.clone(), sender_id: sender.id.clone(), target_id: target.id.clone(), task: task.to_string(), status: Status::Sent, reply: None, failure: None, created_ms: at, updated_ms: at, thread_id: thread_id.map(str::to_string) })
    }

    /// The target's session accepted the nudge: `sent` becomes `delivered`.
    pub fn mark_delivered(&mut self, id: &str) -> Result<Handoff, HandoffError> {
        self.transition(id, "UPDATE handoffs SET status = 'delivered', updated_ms = ?2 WHERE id = ?1 AND status = 'sent'", rusqlite::params![id, now_ms()], "delivered", "sent")
    }

    /// The target answers. Only the target may, only to a hand-off that is still open, and only once. A hand-off that is still `sent`
    /// can be answered: the target can have read and answered it before the supervisor has written down that the nudge was taken.
    pub fn reply(&mut self, id: &str, by_agent: &str, text: &str) -> Result<Handoff, HandoffError> {
        check_text("reply", text, MAX_REPLY)?;
        let tx = Transaction::new(&mut self.conn, TransactionBehavior::Immediate).map_err(sql)?;
        let current = load(&tx, id)?.filter(|h| h.target_id == by_agent).ok_or_else(|| HandoffError::NotFound(id.to_string()))?;
        if !current.status.is_open() {
            return Err(HandoffError::WrongState(format!("hand-off {id} is {}: it has ended, and an answer is given once", current.status.as_str())));
        }
        tx.execute("UPDATE handoffs SET status = 'replied', reply = ?2, updated_ms = ?3 WHERE id = ?1", rusqlite::params![id, text, now_ms()]).map_err(sql)?;
        let updated = load(&tx, id)?.ok_or_else(|| HandoffError::NotFound(id.to_string()))?;
        tx.commit().map_err(sql)?;
        Ok(updated)
    }

    /// It could not be done. Only an open hand-off can fail, and the reason is kept.
    pub fn fail(&mut self, id: &str, reason: &str) -> Result<Handoff, HandoffError> {
        if reason.trim().is_empty() || reason.len() > MAX_REASON || reason.chars().any(|c| c.is_control() && c != '\n' && c != '\t') {
            return Err(HandoffError::Invalid(format!("a reason is 1 to {MAX_REASON} bytes of text")));
        }
        self.transition(id, "UPDATE handoffs SET status = 'failed', failure = ?2, updated_ms = ?3 WHERE id = ?1 AND status IN ('sent', 'delivered')", rusqlite::params![id, reason, now_ms()], "failed", "open")
    }

    /// The owner stops an open hand-off: it fails with `CANCELLED` as its reason, in one step that only an open one passes. What the
    /// target is already doing is not undone, and an answer it gives later is refused because the hand-off has ended.
    pub fn cancel(&mut self, id: &str) -> Result<Handoff, HandoffError> {
        self.transition(id, "UPDATE handoffs SET status = 'failed', failure = ?2, updated_ms = ?3 WHERE id = ?1 AND status IN ('sent', 'delivered')", rusqlite::params![id, CANCELLED, now_ms()], "cancelled", "open")?;
        self.get(id)?.ok_or_else(|| HandoffError::NotFound(id.to_string()))
    }

    /// The owner puts a failed hand-off to its target again: the same hand-off goes back to `sent`, in one step that only a failed one
    /// passes, so two presses make one retry. An answered one is not reopened, and the room a target has is counted as for a new one.
    pub fn retry(&mut self, id: &str) -> Result<Handoff, HandoffError> {
        let tx = Transaction::new(&mut self.conn, TransactionBehavior::Immediate).map_err(sql)?;
        let current = load(&tx, id)?.ok_or_else(|| HandoffError::NotFound(id.to_string()))?;
        if current.status != Status::Failed {
            return Err(HandoffError::WrongState(format!("hand-off {id} is {}: only a failed one can be tried again", current.status.as_str())));
        }
        let open_target: i64 = tx.query_row("SELECT count(*) FROM handoffs WHERE target_id = ?1 AND status IN ('sent', 'delivered')", [&current.target_id], |r| r.get(0)).map_err(sql)?;
        if open_target >= MAX_OPEN_PER_TARGET {
            return Err(HandoffError::TooMany(format!("the agent already has {open_target} open hand-offs (at most {MAX_OPEN_PER_TARGET}): wait for it to answer")));
        }
        let open_project: i64 = tx.query_row("SELECT count(*) FROM handoffs WHERE project = ?1 AND status IN ('sent', 'delivered')", [&current.project], |r| r.get(0)).map_err(sql)?;
        if open_project >= MAX_OPEN_PER_PROJECT {
            return Err(HandoffError::TooMany(format!("the project already has {open_project} open hand-offs (at most {MAX_OPEN_PER_PROJECT}): wait for some to answer")));
        }
        tx.execute("UPDATE handoffs SET status = 'sent', failure = NULL, updated_ms = ?2 WHERE id = ?1 AND status = 'failed'", rusqlite::params![id, now_ms()]).map_err(sql)?;
        let updated = load(&tx, id)?.ok_or_else(|| HandoffError::NotFound(id.to_string()))?;
        tx.commit().map_err(sql)?;
        Ok(updated)
    }

    fn transition(&mut self, id: &str, statement: &str, params: impl rusqlite::Params, to: &str, from: &str) -> Result<Handoff, HandoffError> {
        let tx = Transaction::new(&mut self.conn, TransactionBehavior::Immediate).map_err(sql)?;
        let changed = tx.execute(statement, params).map_err(sql)?;
        let current = load(&tx, id)?.ok_or_else(|| HandoffError::NotFound(id.to_string()))?;
        if changed == 0 {
            return Err(HandoffError::WrongState(format!("hand-off {id} is {}: it cannot become {to}, only a {from} one can", current.status.as_str())));
        }
        tx.commit().map_err(sql)?;
        Ok(current)
    }

    /// One hand-off, whoever asks: for the window and the supervisor, which are not agents.
    pub fn get(&self, id: &str) -> Result<Option<Handoff>, HandoffError> {
        load(&self.conn, id)
    }

    /// A hand-off as one of its two ends reads it. Anyone else is told there is no such hand-off, the same as for an id that
    /// does not exist. The sender reading a hand-off that has ended is what takes it off `check_replies`.
    pub fn read_as(&mut self, id: &str, agent: &str) -> Result<Handoff, HandoffError> {
        let tx = Transaction::new(&mut self.conn, TransactionBehavior::Immediate).map_err(sql)?;
        let found = load(&tx, id)?.filter(|h| h.sender_id == agent || h.target_id == agent).ok_or_else(|| HandoffError::NotFound(id.to_string()))?;
        if found.sender_id == agent && !found.status.is_open() {
            tx.execute("UPDATE handoffs SET sender_seen = 1 WHERE id = ?1", [id]).map_err(sql)?;
            tx.commit().map_err(sql)?;
        }
        Ok(found)
    }

    /// What a sender has out: its open hand-offs, and the ones that ended and that it has not yet read, oldest first.
    pub fn check_replies(&self, sender: &str) -> Result<Vec<Handoff>, HandoffError> {
        let mut statement = self
            .conn
            .prepare(&format!("SELECT {COLUMNS} FROM handoffs WHERE sender_id = ?1 AND (status IN ('sent', 'delivered') OR sender_seen = 0) ORDER BY rowid"))
            .map_err(sql)?;
        let rows = statement.query_map([sender], row_handoff).map_err(sql)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(sql)
    }

    /// The hand-offs of a project, newest first, for the window.
    pub fn list(&self, project: &str) -> Result<Vec<Handoff>, HandoffError> {
        let mut statement = self.conn.prepare(&format!("SELECT {COLUMNS} FROM handoffs WHERE project = ?1 ORDER BY rowid DESC")).map_err(sql)?;
        let rows = statement.query_map([project], row_handoff).map_err(sql)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(sql)
    }

    /// Every open hand-off of every project, oldest first: what a start of the app finds that the last run left unfinished.
    pub fn open_all(&self) -> Result<Vec<Handoff>, HandoffError> {
        let mut statement = self.conn.prepare(&format!("SELECT {COLUMNS} FROM handoffs WHERE status IN ('sent', 'delivered') ORDER BY rowid")).map_err(sql)?;
        let rows = statement.query_map([], row_handoff).map_err(sql)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(sql)
    }

    /// The open hand-offs of a target, oldest first: what its session still owes an answer to.
    pub fn open_for(&self, target: &str) -> Result<Vec<Handoff>, HandoffError> {
        let mut statement = self.conn.prepare(&format!("SELECT {COLUMNS} FROM handoffs WHERE target_id = ?1 AND status IN ('sent', 'delivered') ORDER BY rowid")).map_err(sql)?;
        let rows = statement.query_map([target], row_handoff).map_err(sql)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(sql)
    }
}
