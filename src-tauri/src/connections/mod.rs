//! The connections of the owner (ADR 0023): a name, a kind, an address, and the places a secret goes, kept in
//! `connections.db`, a SQLite file of Dream Command's own, with the last tool list of each connection and what each agent was
//! allowed to use.
//!
//! A secret is never stored here, only a reference to where it is (`keychain:notion`, `bitwarden:SECRET_ID`): the store keeps the text
//! it was given and no more. The file is marked and numbered like `agents.db` (ADR 0021): a newer layout is not ours to write
//! to and a file made by something else, the agents file and the session log included, is left as it was.
//!
//! What an agent is offered is decided here: a tool is offered to an agent only when the owner allowed it and the tool is still
//! the tool that was allowed, by a hash of its description and input schema. A new tool is never allowed by default.

use std::collections::BTreeSet;
use std::fmt;
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::supervisor::engine::valid_field;

mod adapters;
mod gateway;
pub mod secrets;
mod service;

pub use adapters::{adapter_for, Adapter, AdapterError, HttpAdapter, Limits, StdioAdapter, ToolOutput};

pub use secrets::{EnvProvider, KeychainProvider, Reason, SecretError, SecretProvider, SecretValue, Secrets, KEYCHAIN_SERVICE};
pub use service::{Connections, ConnectionsError};

/// The layout of the file, kept in SQLite's `user_version`.
const LAYOUT_VERSION: i64 = 1;
/// What marks the file as this one ("DCCN"); the agents file is "DCAG" and the session log has no mark.
pub const APPLICATION_ID: i64 = 0x4443_434E;
const BUSY_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_NAME: usize = 32;
const MAX_REFERENCE: usize = 512;
const MAX_PLACES: usize = 16;
const MAX_ADDRESS_PARTS: usize = 64;
const MAX_TOOLS: usize = 1000;
const MAX_TOOL_NAME: usize = 128;
const MAX_DESCRIPTION: usize = 32 * 1024;
const MAX_SCHEMA: usize = 128 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectionError {
    Io(String),
    Sql(String),
    /// The file was written by a newer layout.
    UnsupportedLayout { found: i64, supported: i64 },
    /// The file is a database with tables of its own, not this one.
    NotAConnectionsFile(String),
    /// A field that is not allowed, and what is allowed.
    Invalid(String),
    NotFound(String),
    /// Another connection has this name, in any case.
    NameTaken(String),
}

impl fmt::Display for ConnectionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ConnectionError::Io(why) => write!(f, "the connections file could not be reached: {why}"),
            ConnectionError::Sql(why) => write!(f, "the connections file could not be used: {why}"),
            ConnectionError::UnsupportedLayout { found, supported } => {
                write!(f, "the connections file was written by a newer layout ({found}); this version reads layout {supported}")
            }
            ConnectionError::NotAConnectionsFile(why) => write!(f, "this file is not a connections file: {why}"),
            ConnectionError::Invalid(why) => write!(f, "{why}"),
            ConnectionError::NotFound(what) => write!(f, "there is no {what:?}"),
            ConnectionError::NameTaken(name) => write!(f, "there is already a connection named {name:?}"),
        }
    }
}

fn sql(e: rusqlite::Error) -> ConnectionError {
    ConnectionError::Sql(e.to_string())
}

fn invalid<T>(why: String) -> Result<T, ConnectionError> {
    Err(ConnectionError::Invalid(why))
}

/// What a connection speaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub enum ConnectionKind {
    McpStdio,
    McpHttp,
    HttpApi,
}

impl ConnectionKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ConnectionKind::McpStdio => "mcp-stdio",
            ConnectionKind::McpHttp => "mcp-http",
            ConnectionKind::HttpApi => "http-api",
        }
    }

    pub fn parse(text: &str) -> Option<ConnectionKind> {
        match text {
            "mcp-stdio" => Some(ConnectionKind::McpStdio),
            "mcp-http" => Some(ConnectionKind::McpHttp),
            "http-api" => Some(ConnectionKind::HttpApi),
            _ => None,
        }
    }
}

/// Where one secret goes (an environment variable of a spawned server, or an HTTP header) and the reference to it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SecretPlace {
    pub name: String,
    pub reference: String,
}

/// What the owner gives to make a connection. The address is a command and its arguments for `mcp-stdio`, and one URL for
/// `mcp-http`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewConnection {
    pub name: String,
    pub kind: ConnectionKind,
    pub address: Vec<String>,
    pub secrets: Vec<SecretPlace>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ConnectionRecord {
    pub id: String,
    pub name: String,
    pub kind: ConnectionKind,
    pub address: Vec<String>,
    pub secrets: Vec<SecretPlace>,
}

/// A tool as the connection gave it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Tool {
    pub name: String,
    pub description: String,
    pub input_schema: Value,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct StoredTool {
    pub tool: Tool,
    pub hash: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub enum ToolStatus {
    /// The owner has not allowed it to the agent.
    New,
    /// Allowed, and it is the tool that was allowed.
    Allowed,
    /// Allowed once, and its description or schema is not what it was.
    Changed,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ToolState {
    pub tool: Tool,
    pub hash: String,
    pub status: ToolStatus,
}

/// A tool an agent is offered, with the connection it belongs to.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct OfferedTool {
    pub connection_id: String,
    pub connection_name: String,
    pub tool: Tool,
}

/// The object with its keys in order, so that the same schema written in another order is the same text.
fn canonical(value: &Value) -> String {
    match value {
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let parts: Vec<String> = keys.into_iter().map(|k| format!("{}:{}", Value::String(k.clone()), canonical(&map[k]))).collect();
            format!("{{{}}}", parts.join(","))
        }
        Value::Array(items) => format!("[{}]", items.iter().map(canonical).collect::<Vec<_>>().join(",")),
        other => other.to_string(),
    }
}

/// SHA-256 over the description and the canonical input schema, in hex. The length of the description goes first so that no
/// description and schema can be moved into each other to give the same hash.
pub fn tool_hash(tool: &Tool) -> String {
    let mut hasher = Sha256::new();
    hasher.update((tool.description.len() as u64).to_le_bytes());
    hasher.update(tool.description.as_bytes());
    hasher.update(canonical(&tool.input_schema).as_bytes());
    hasher.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

fn name_ok(name: &str) -> bool {
    !name.is_empty() && name.len() <= MAX_NAME && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}

fn env_name_ok(name: &str) -> bool {
    let mut bytes = name.bytes();
    name.len() <= 128 && bytes.next().is_some_and(|b| b.is_ascii_alphabetic() || b == b'_') && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

fn header_name_ok(name: &str) -> bool {
    !name.is_empty() && name.len() <= 128 && name.bytes().all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+.^_`|~-".contains(&b))
}

/// `scheme:locator`, the scheme in lower-case letters, digits and `+.-`, and something after the colon.
fn reference_ok(reference: &str) -> bool {
    if !valid_field(reference) || reference.len() > MAX_REFERENCE {
        return false;
    }
    match reference.split_once(':') {
        Some((scheme, locator)) => {
            !locator.is_empty() && scheme.bytes().next().is_some_and(|b| b.is_ascii_lowercase()) && scheme.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"+.-".contains(&b))
        }
        None => false,
    }
}

/// Whether an http(s) address holds a credential: a user name or password, or a query parameter that is named like a key, a token, a
/// secret or a password. An address is stored and shown in clear, so a credential does not belong in one (ADR 0023 decision 7).
pub(crate) fn address_carries_credential(address: &str) -> bool {
    let Ok(url) = url::Url::parse(address) else { return false };
    if !url.username().is_empty() || url.password().is_some() {
        return true;
    }
    url.query_pairs().any(|(name, _)| {
        let name: String = name.to_lowercase().chars().filter(|c| *c != '-' && *c != '_').collect();
        ["key", "token", "secret", "sig", "signature", "auth", "authorization", "bearer"].iter().any(|n| name.ends_with(n)) || name.contains("password") || name.contains("passwd") || name.contains("credential")
    })
}

fn check_connection(new: &NewConnection) -> Result<(), ConnectionError> {
    if !name_ok(&new.name) {
        return invalid(format!("a connection's name is 1 to {MAX_NAME} letters, digits and -: it is the front of the names of its tools"));
    }
    if new.address.is_empty() || new.address.len() > MAX_ADDRESS_PARTS || new.address.iter().any(|part| !valid_field(part)) {
        return invalid(format!("an address is 1 to {MAX_ADDRESS_PARTS} parts, none empty, with no control characters or invisible formatting marks"));
    }
    if matches!(new.kind, ConnectionKind::McpHttp | ConnectionKind::HttpApi) {
        let url = &new.address[0];
        let host = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"));
        if new.address.len() != 1 || host.is_none_or(|h| h.is_empty()) {
            return invalid(format!("a {} connection's address is one URL, beginning http:// or https://", new.kind.as_str()));
        }
        if address_carries_credential(url) {
            return invalid(adapters::http::ADDRESS_CREDENTIAL.to_string());
        }
    }
    if new.secrets.len() > MAX_PLACES {
        return invalid(format!("a connection has at most {MAX_PLACES} places for a secret"));
    }
    let mut seen = BTreeSet::new();
    for place in &new.secrets {
        let name_fits = match new.kind {
            ConnectionKind::McpStdio => env_name_ok(&place.name),
            ConnectionKind::McpHttp | ConnectionKind::HttpApi => header_name_ok(&place.name),
        };
        if !name_fits {
            return invalid(format!("{:?} is not a name for a secret's place: an environment variable for mcp-stdio, an HTTP header for mcp-http or http-api", place.name));
        }
        if !reference_ok(&place.reference) {
            return invalid(format!("a secret is given as a reference, `scheme:place` (keychain:notion, bitwarden:SECRET_ID, op:vault/item/field), of at most {MAX_REFERENCE} bytes; {:?} is not one", place.name));
        }
        if place.reference.split_once(':').is_some_and(|(scheme, _)| scheme.eq_ignore_ascii_case("env")) {
            return invalid(format!("{:?} names an environment variable. That variable is visible to other programs running as you. Use the keychain, Bitwarden, or 1Password.", place.name));
        }
        if !seen.insert(place.name.to_ascii_lowercase()) {
            return invalid(format!("{:?} is named twice", place.name));
        }
    }
    Ok(())
}

fn check_tools(tools: &[Tool]) -> Result<(), ConnectionError> {
    if tools.len() > MAX_TOOLS {
        return invalid(format!("a connection lists at most {MAX_TOOLS} tools"));
    }
    let mut seen = BTreeSet::new();
    for tool in tools {
        if !valid_field(&tool.name) || tool.name.len() > MAX_TOOL_NAME {
            return invalid(format!("a tool's name is 1 to {MAX_TOOL_NAME} bytes with no control characters or invisible formatting marks; {:?} is not one", tool.name));
        }
        if tool.description.len() > MAX_DESCRIPTION || tool.description.contains('\0') {
            return invalid(format!("the description of {:?} is more than {MAX_DESCRIPTION} bytes or holds a NUL", tool.name));
        }
        if canonical(&tool.input_schema).len() > MAX_SCHEMA || canonical(&tool.input_schema).contains('\0') {
            return invalid(format!("the input schema of {:?} is more than {MAX_SCHEMA} bytes", tool.name));
        }
        if !seen.insert(tool.name.as_str()) {
            return invalid(format!("the list names {:?} twice", tool.name));
        }
    }
    Ok(())
}

pub struct ConnectionStore {
    conn: Connection,
    next: AtomicU32,
}

const COLUMNS: &str = "id, name, kind, address, secrets";

fn row_record(r: &rusqlite::Row<'_>) -> rusqlite::Result<ConnectionRecord> {
    let kind: String = r.get(2)?;
    let address: String = r.get(3)?;
    let secrets: String = r.get(4)?;
    let bad = |what: &str| rusqlite::Error::FromSqlConversionFailure(2, rusqlite::types::Type::Text, what.to_string().into());
    Ok(ConnectionRecord {
        id: r.get(0)?,
        name: r.get(1)?,
        kind: ConnectionKind::parse(&kind).ok_or_else(|| bad("a kind this version does not know"))?,
        address: serde_json::from_str(&address).map_err(|e| bad(&e.to_string()))?,
        secrets: serde_json::from_str(&secrets).map_err(|e| bad(&e.to_string()))?,
    })
}

fn row_tool(r: &rusqlite::Row<'_>, at: usize) -> rusqlite::Result<Tool> {
    let schema: String = r.get(at + 2)?;
    let input_schema = serde_json::from_str(&schema).map_err(|e| rusqlite::Error::FromSqlConversionFailure(at + 2, rusqlite::types::Type::Text, e.to_string().into()))?;
    Ok(Tool { name: r.get(at)?, description: r.get(at + 1)?, input_schema })
}

impl ConnectionStore {
    /// Opens the file at `path`, making it and its folders when they are not there.
    pub fn open(path: &Path) -> Result<ConnectionStore, ConnectionError> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent).map_err(|e| ConnectionError::Io(e.to_string()))?;
            }
        }
        let mut conn = Connection::open(path).map_err(sql)?;
        conn.busy_timeout(BUSY_TIMEOUT).map_err(sql)?;
        // Read before writing anything, in one statement, so a file that is not ours is left as it was.
        let (found, application, objects): (i64, i64, i64) = conn
            .query_row(
                "SELECT u.user_version, a.application_id, (SELECT count(*) FROM sqlite_master) FROM pragma_user_version AS u, pragma_application_id AS a",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .map_err(sql)?;
        if found > LAYOUT_VERSION && application == APPLICATION_ID {
            return Err(ConnectionError::UnsupportedLayout { found, supported: LAYOUT_VERSION });
        }
        if application != APPLICATION_ID && (found != 0 || application != 0 || objects > 0) {
            return Err(ConnectionError::NotAConnectionsFile(format!("it holds {objects} table, index or trigger definitions, layout {found} and no mark of ours (application id {application}), so it was made by something else, the agents file and the session log included")));
        }
        {
            let tx = Transaction::new(&mut conn, TransactionBehavior::Immediate).map_err(sql)?;
            tx.execute_batch(&format!(
                "CREATE TABLE IF NOT EXISTS connections (
                     id TEXT PRIMARY KEY CHECK (length(id) > 0),
                     name TEXT NOT NULL COLLATE NOCASE UNIQUE CHECK (length(name) > 0),
                     kind TEXT NOT NULL,
                     address TEXT NOT NULL,
                     secrets TEXT NOT NULL
                 );
                 CREATE TABLE IF NOT EXISTS tools (
                     connection_id TEXT NOT NULL REFERENCES connections(id) ON DELETE CASCADE,
                     name TEXT NOT NULL,
                     description TEXT NOT NULL,
                     schema TEXT NOT NULL,
                     hash TEXT NOT NULL,
                     PRIMARY KEY (connection_id, name)
                 );
                 CREATE TABLE IF NOT EXISTS allowed (
                     agent_id TEXT NOT NULL CHECK (length(agent_id) > 0),
                     connection_id TEXT NOT NULL REFERENCES connections(id) ON DELETE CASCADE,
                     tool TEXT NOT NULL,
                     hash TEXT NOT NULL,
                     PRIMARY KEY (agent_id, connection_id, tool)
                 );
                 CREATE TABLE IF NOT EXISTS strict_mode (
                     agent_id TEXT PRIMARY KEY CHECK (length(agent_id) > 0),
                     enabled INTEGER NOT NULL CHECK (enabled IN (0, 1))
                 );
                 CREATE TABLE IF NOT EXISTS approved_use (
                     agent_id TEXT NOT NULL CHECK (length(agent_id) > 0),
                     connection_id TEXT NOT NULL REFERENCES connections(id) ON DELETE CASCADE,
                     approved_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ', 'now')),
                     PRIMARY KEY (agent_id, connection_id)
                 );
                 PRAGMA application_id = {APPLICATION_ID};
                 PRAGMA user_version = {LAYOUT_VERSION};"
            ))
            .map_err(sql)?;
            tx.commit().map_err(sql)?;
        }
        conn.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(())).map_err(sql)?;
        conn.execute_batch("PRAGMA synchronous = FULL; PRAGMA foreign_keys = ON").map_err(sql)?;
        Ok(ConnectionStore { conn, next: AtomicU32::new(0) })
    }

    /// The journal mode, the synchronous level and whether links between tables are checked by the file itself, as this
    /// handle has them: `("wal", 2, 1)`.
    pub fn settings(&self) -> Result<(String, i64, i64), ConnectionError> {
        let mode: String = self.conn.query_row("PRAGMA journal_mode", [], |r| r.get(0)).map_err(sql)?;
        let synchronous: i64 = self.conn.query_row("PRAGMA synchronous", [], |r| r.get(0)).map_err(sql)?;
        let foreign: i64 = self.conn.query_row("PRAGMA foreign_keys", [], |r| r.get(0)).map_err(sql)?;
        Ok((mode, synchronous, foreign))
    }

    fn new_id(&self) -> String {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        format!("c{nanos:x}-{}", self.next.fetch_add(1, Ordering::SeqCst))
    }

    pub fn create(&mut self, new: &NewConnection) -> Result<ConnectionRecord, ConnectionError> {
        check_connection(new)?;
        let id = self.new_id();
        let address = serde_json::to_string(&new.address).map_err(|e| ConnectionError::Invalid(e.to_string()))?;
        let secrets = serde_json::to_string(&new.secrets).map_err(|e| ConnectionError::Invalid(e.to_string()))?;
        let result = self.conn.execute(
            "INSERT INTO connections (id, name, kind, address, secrets) VALUES (?1, ?2, ?3, ?4, ?5)",
            rusqlite::params![id, new.name, new.kind.as_str(), address, secrets],
        );
        match result {
            Ok(_) => Ok(ConnectionRecord { id, name: new.name.clone(), kind: new.kind, address: new.address.clone(), secrets: new.secrets.clone() }),
            Err(rusqlite::Error::SqliteFailure(f, _)) if f.code == rusqlite::ErrorCode::ConstraintViolation => Err(ConnectionError::NameTaken(new.name.clone())),
            Err(e) => Err(sql(e)),
        }
    }

    pub fn get(&self, id: &str) -> Result<Option<ConnectionRecord>, ConnectionError> {
        self.conn.query_row(&format!("SELECT {COLUMNS} FROM connections WHERE id = ?1"), [id], row_record).optional().map_err(sql)
    }

    /// The connections, in the order they were made.
    pub fn list(&self) -> Result<Vec<ConnectionRecord>, ConnectionError> {
        let mut statement = self.conn.prepare(&format!("SELECT {COLUMNS} FROM connections ORDER BY rowid")).map_err(sql)?;
        let rows = statement.query_map([], row_record).map_err(sql)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(sql)
    }

    /// Removes a connection with its tools and what was allowed of it.
    pub fn remove(&mut self, id: &str) -> Result<(), ConnectionError> {
        match self.conn.execute("DELETE FROM connections WHERE id = ?1", [id]).map_err(sql)? {
            0 => Err(ConnectionError::NotFound(id.to_string())),
            _ => Ok(()),
        }
    }

    /// Makes `tools` the stored list of a connection, in one transaction: a list that is refused leaves the stored one as it
    /// was. What was allowed is not touched; a tool whose hash is not the one allowed is simply no longer offered.
    pub fn replace_tools(&mut self, connection_id: &str, tools: &[Tool]) -> Result<(), ConnectionError> {
        check_tools(tools)?;
        let tx = Transaction::new(&mut self.conn, TransactionBehavior::Immediate).map_err(sql)?;
        let known: Option<i64> = tx.query_row("SELECT 1 FROM connections WHERE id = ?1", [connection_id], |r| r.get(0)).optional().map_err(sql)?;
        if known.is_none() {
            return Err(ConnectionError::NotFound(connection_id.to_string()));
        }
        tx.execute("DELETE FROM tools WHERE connection_id = ?1", [connection_id]).map_err(sql)?;
        for tool in tools {
            tx.execute(
                "INSERT INTO tools (connection_id, name, description, schema, hash) VALUES (?1, ?2, ?3, ?4, ?5)",
                rusqlite::params![connection_id, tool.name, tool.description, canonical(&tool.input_schema), tool_hash(tool)],
            )
            .map_err(sql)?;
        }
        tx.commit().map_err(sql)
    }

    /// The stored tool list of a connection, by name.
    pub fn tools(&self, connection_id: &str) -> Result<Vec<StoredTool>, ConnectionError> {
        let mut statement = self.conn.prepare("SELECT name, description, schema, hash FROM tools WHERE connection_id = ?1 ORDER BY name").map_err(sql)?;
        let rows = statement.query_map([connection_id], |r| Ok(StoredTool { tool: row_tool(r, 0)?, hash: r.get(3)? })).map_err(sql)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(sql)
    }

    /// Each tool of a connection against what the owner allowed to this agent.
    pub fn tool_states(&self, agent_id: &str, connection_id: &str) -> Result<Vec<ToolState>, ConnectionError> {
        if self.get(connection_id)?.is_none() {
            return Err(ConnectionError::NotFound(connection_id.to_string()));
        }
        let mut statement = self
            .conn
            .prepare(
                "SELECT t.name, t.description, t.schema, t.hash, a.hash FROM tools t
                 LEFT JOIN allowed a ON a.connection_id = t.connection_id AND a.tool = t.name AND a.agent_id = ?1
                 WHERE t.connection_id = ?2 ORDER BY t.name",
            )
            .map_err(sql)?;
        let rows = statement
            .query_map([agent_id, connection_id], |r| {
                let hash: String = r.get(3)?;
                let allowed: Option<String> = r.get(4)?;
                let status = match allowed {
                    None => ToolStatus::New,
                    Some(h) if h == hash => ToolStatus::Allowed,
                    Some(_) => ToolStatus::Changed,
                };
                Ok(ToolState { tool: row_tool(r, 0)?, hash, status })
            })
            .map_err(sql)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(sql)
    }

    /// Allows a tool of a connection to an agent, as it is now: its stored hash is what is kept. Only a tool the connection
    /// listed can be allowed.
    pub fn allow(&mut self, agent_id: &str, connection_id: &str, tool: &str) -> Result<(), ConnectionError> {
        if !valid_field(agent_id) {
            return invalid("an agent is named by its id".to_string());
        }
        let hash: Option<String> = self.conn.query_row("SELECT hash FROM tools WHERE connection_id = ?1 AND name = ?2", [connection_id, tool], |r| r.get(0)).optional().map_err(sql)?;
        let hash = hash.ok_or_else(|| ConnectionError::NotFound(tool.to_string()))?;
        self.conn.execute("INSERT OR REPLACE INTO allowed (agent_id, connection_id, tool, hash) VALUES (?1, ?2, ?3, ?4)", [agent_id, connection_id, tool, &hash]).map_err(sql)?;
        Ok(())
    }

    pub fn disallow(&mut self, agent_id: &str, connection_id: &str, tool: &str) -> Result<(), ConnectionError> {
        self.conn.execute("DELETE FROM allowed WHERE agent_id = ?1 AND connection_id = ?2 AND tool = ?3", [agent_id, connection_id, tool]).map_err(sql)?;
        Ok(())
    }

    /// The tools an agent is offered: those the owner allowed that are still the tools that were allowed, by connection in the
    /// order they were made and then by name.
    pub fn offered(&self, agent_id: &str) -> Result<Vec<OfferedTool>, ConnectionError> {
        let mut statement = self
            .conn
            .prepare(
                "SELECT c.id, c.name, t.name, t.description, t.schema FROM allowed a
                 JOIN connections c ON c.id = a.connection_id
                 JOIN tools t ON t.connection_id = a.connection_id AND t.name = a.tool AND t.hash = a.hash
                 WHERE a.agent_id = ?1 ORDER BY c.rowid, t.name",
            )
            .map_err(sql)?;
        let rows = statement.query_map([agent_id], |r| Ok(OfferedTool { connection_id: r.get(0)?, connection_name: r.get(1)?, tool: row_tool(r, 2)? })).map_err(sql)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(sql)
    }

    /// Whether the agent is started with the gateway as the only MCP server it sees. Off until turned on.
    pub fn strict(&self, agent_id: &str) -> Result<bool, ConnectionError> {
        let on: Option<i64> = self.conn.query_row("SELECT enabled FROM strict_mode WHERE agent_id = ?1", [agent_id], |r| r.get(0)).optional().map_err(sql)?;
        Ok(on == Some(1))
    }

    pub fn set_strict(&mut self, agent_id: &str, on: bool) -> Result<(), ConnectionError> {
        if !valid_field(agent_id) {
            return invalid("an agent is named by its id".to_string());
        }
        self.conn.execute("INSERT OR REPLACE INTO strict_mode (agent_id, enabled) VALUES (?1, ?2)", rusqlite::params![agent_id, on as i64]).map_err(sql)?;
        Ok(())
    }

    /// Whether the owner has let this agent use this connection: the first call of an agent to a connection is the owner's to allow
    /// (ADR 0023 decision 11), and this is the record of that. It goes with the connection, so a connection made again under the
    /// same name is asked again, and with the agent.
    pub fn use_approved(&self, agent_id: &str, connection_id: &str) -> Result<bool, ConnectionError> {
        let found: Option<i64> = self.conn.query_row("SELECT 1 FROM approved_use WHERE agent_id = ?1 AND connection_id = ?2", [agent_id, connection_id], |r| r.get(0)).optional().map_err(sql)?;
        Ok(found.is_some())
    }

    /// Records that the owner let this agent use this connection. Twice is the same as once.
    pub fn approve_use(&mut self, agent_id: &str, connection_id: &str) -> Result<(), ConnectionError> {
        if !valid_field(agent_id) {
            return invalid("an agent is named by its id".to_string());
        }
        if self.get(connection_id)?.is_none() {
            return Err(ConnectionError::NotFound(connection_id.to_string()));
        }
        self.conn.execute("INSERT OR IGNORE INTO approved_use (agent_id, connection_id) VALUES (?1, ?2)", [agent_id, connection_id]).map_err(sql)?;
        Ok(())
    }

    /// Deletes what belongs to an agent that is not in `live_agents`, which is the ids of `agents.db` as the caller has just
    /// read them (the two files cannot keep each other honest); it returns how many rows went. The caller calls it when it
    /// writes here, and never with a list it could not read: an empty one deletes every agent's rows.
    pub fn prune(&mut self, live_agents: &[String]) -> Result<usize, ConnectionError> {
        let live: BTreeSet<&str> = live_agents.iter().map(String::as_str).collect();
        let tx = Transaction::new(&mut self.conn, TransactionBehavior::Immediate).map_err(sql)?;
        let mut gone = BTreeSet::new();
        for table in ["allowed", "strict_mode", "approved_use"] {
            let mut statement = tx.prepare(&format!("SELECT DISTINCT agent_id FROM {table}")).map_err(sql)?;
            let ids = statement.query_map([], |r| r.get::<_, String>(0)).map_err(sql)?.collect::<Result<Vec<_>, _>>().map_err(sql)?;
            gone.extend(ids.into_iter().filter(|id| !live.contains(id.as_str())));
        }
        let mut removed = 0;
        for id in &gone {
            removed += tx.execute("DELETE FROM allowed WHERE agent_id = ?1", [id]).map_err(sql)?;
            removed += tx.execute("DELETE FROM strict_mode WHERE agent_id = ?1", [id]).map_err(sql)?;
            removed += tx.execute("DELETE FROM approved_use WHERE agent_id = ?1", [id]).map_err(sql)?;
        }
        tx.commit().map_err(sql)?;
        Ok(removed)
    }
}
