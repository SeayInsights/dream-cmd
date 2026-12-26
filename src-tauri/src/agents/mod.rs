//! The agents of a project (ADR 0021): a name, the backend that runs it, the model it runs on, a role, and the one agent
//! it answers to, kept in `agents.db`, a SQLite file of Dream Command's own.
//!
//! The file is not the session log. The log is append-only and refuses a newer layout, a file with tables and no layout number, and this file by its mark (ADR 0017, ADR 0021);
//! an agent is edited and removed, so it lives in a file of its own, numbered by `user_version` the same way: a newer file
//! is not ours to write to and a file made by something else is left as it was.
//!
//! A project is the folder the app has open, as the caller names it (the caller makes the folder canonical). Which agent
//! answers to which is held here, in one write transaction, so two writers cannot make a cycle between them.

use std::fmt;
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior};

use crate::supervisor::backend::valid_model;
use crate::supervisor::engine::valid_field;

/// The layout of the file, kept in SQLite's `user_version`. Layout 2 adds `profile`. Layout 3 adds `skills` and
/// `skill_equipment`. Layout 4 adds `tool_rules_json`. A file at an older layout with this application's mark is altered in place.
const LAYOUT_VERSION: i64 = 4;
const MAX_SKILLS: usize = 80;
const MAX_SKILL_NAME: usize = 80;
const MAX_SKILL_DESCRIPTION: usize = 400;
const MAX_SKILL_BODY: usize = 6_000;
/// What marks the file as this one, kept in SQLite's `application_id` ("DCAG"). The session log is layout 1 as well, so the
/// layout number alone cannot tell the two files of Dream Command apart.
pub const APPLICATION_ID: i64 = 0x4443_4147;
const BUSY_TIMEOUT: Duration = Duration::from_secs(10);
/// The longest a model name may be, and the longest a backend name.
const MAX_MODEL: usize = 128;
const MAX_BACKEND: usize = 64;
const MAX_NAME: usize = 128;
const MAX_ROLE: usize = 8000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentError {
    Io(String),
    Sql(String),
    /// The file was written by a newer layout.
    UnsupportedLayout { found: i64, supported: i64 },
    /// The file is a database with tables of its own, not this one.
    NotAnAgentsFile(String),
    /// A field that is not allowed, and what is allowed.
    Invalid(String),
    NotFound(String),
    /// Another agent of the project has this name.
    NameTaken(String),
    /// The orchestrator rule that was broken, in words.
    Orchestrator(String),
}

impl fmt::Display for AgentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AgentError::Io(why) => write!(f, "the agents file could not be reached: {why}"),
            AgentError::Sql(why) => write!(f, "the agents file could not be used: {why}"),
            AgentError::UnsupportedLayout { found, supported } => {
                write!(f, "the agents file was written by a newer layout ({found}); this version reads layout {supported}")
            }
            AgentError::NotAnAgentsFile(why) => write!(f, "this file is not an agents file: {why}"),
            AgentError::Invalid(why) => write!(f, "{why}"),
            AgentError::NotFound(id) => write!(f, "there is no agent {id:?}"),
            AgentError::NameTaken(name) => write!(f, "the project already has an agent named {name:?}"),
            AgentError::Orchestrator(why) => write!(f, "{why}"),
        }
    }
}

fn sql(e: rusqlite::Error) -> AgentError {
    AgentError::Sql(e.to_string())
}

/// What the owner gives to make an agent. `model: None` is the backend's own default.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewAgent {
    pub project: String,
    pub name: String,
    pub backend: String,
    pub model: Option<String>,
    pub role: String,
    /// `reviewer`, `builder`, `research`, `custom`, or none for the profile in the rules file.
    pub profile: Option<String>,
}

/// What an edit replaces. The project and the orchestrator are not edited here: an agent stays in its project, and who it
/// answers to is `set_orchestrator`'s, which checks the rules.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentChanges {
    pub name: String,
    pub backend: String,
    pub model: Option<String>,
    pub role: String,
    /// `reviewer`, `builder`, `research`, `custom`, or none for the profile in the rules file.
    pub profile: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Agent {
    pub id: String,
    pub project: String,
    pub name: String,
    pub backend: String,
    pub model: Option<String>,
    pub role: String,
    /// The agent this one answers to, in the same project.
    pub orchestrator_id: Option<String>,
    /// The gate profile for this agent's sessions, or none for the profile in the rules file.
    /// `reviewer`, `builder`, `research`, `custom`, or none.
    pub profile: Option<String>,
    /// Per-tool `allow` / `ask` / `deny` overrides for this agent's sessions.
    #[serde(default)]
    pub tool_rules: std::collections::BTreeMap<String, String>,
}

pub struct AgentStore {
    conn: Connection,
    next: AtomicU32,
}

fn backend_ok(backend: &str) -> bool {
    !backend.is_empty() && backend.len() <= MAX_BACKEND && backend.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

/// `reviewer`, `builder`, `research`, `custom`, or none. Anything else is refused. The stored word has no extra space.
pub fn profile_word(profile: &Option<String>) -> Result<Option<String>, AgentError> {
    match profile.as_deref().map(str::trim).filter(|word| !word.is_empty()) {
        None => Ok(None),
        Some("reviewer") => Ok(Some("reviewer".to_string())),
        Some("builder") => Ok(Some("builder".to_string())),
        Some("research") => Ok(Some("research".to_string())),
        Some("custom") => Ok(Some("custom".to_string())),
        Some(other) => Err(AgentError::Invalid(format!("{other:?} is not a gate profile: reviewer, builder, research, custom, or none for the app's profile"))),
    }
}

fn check_fields(name: &str, backend: &str, model: &Option<String>, role: &str, profile: &Option<String>) -> Result<Option<String>, AgentError> {
    if !valid_field(name) || name.chars().count() > MAX_NAME {
        return Err(AgentError::Invalid(format!("an agent's name is 1 to {MAX_NAME} characters with no control characters or invisible formatting marks")));
    }
    if !backend_ok(backend) {
        return Err(AgentError::Invalid(format!("a backend is named by 1 to {MAX_BACKEND} lower-case letters, digits, - and _")));
    }
    if let Some(model) = model {
        if !valid_model(model) {
            return Err(AgentError::Invalid(format!("{model:?} is not a model name: 1 to {MAX_MODEL} letters, digits and . - _ : [ ] /, not starting with -; leave it out for the backend's own default")));
        }
    }
    if role.len() > MAX_ROLE || role.chars().any(|c| c.is_control() && c != '\n' && c != '\t') {
        return Err(AgentError::Invalid(format!("a role is at most {MAX_ROLE} bytes of text")));
    }
    profile_word(profile)
}

const COLUMNS: &str = "id, project, name, backend, model, role, orchestrator_id, profile, tool_rules_json";

fn parse_tool_rules(json: &str) -> std::collections::BTreeMap<String, String> {
    serde_json::from_str(json).unwrap_or_default()
}

fn row_agent(r: &rusqlite::Row<'_>) -> rusqlite::Result<Agent> {
    let raw_rules: String = r.get(8)?;
    Ok(Agent {
        id: r.get(0)?,
        project: r.get(1)?,
        name: r.get(2)?,
        backend: r.get(3)?,
        model: r.get(4)?,
        role: r.get(5)?,
        orchestrator_id: r.get(6)?,
        profile: r.get(7)?,
        tool_rules: parse_tool_rules(&raw_rules),
    })
}

fn load(conn: &Connection, id: &str) -> Result<Option<Agent>, AgentError> {
    conn.query_row(&format!("SELECT {COLUMNS} FROM agents WHERE id = ?1"), [id], row_agent).optional().map_err(sql)
}

fn is_name_clash(e: &rusqlite::Error) -> bool {
    matches!(e, rusqlite::Error::SqliteFailure(f, _) if f.code == rusqlite::ErrorCode::ConstraintViolation)
}

impl AgentStore {
    /// Opens the file at `path`, making it and its folders when they are not there.
    pub fn open(path: &Path) -> Result<AgentStore, AgentError> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent).map_err(|e| AgentError::Io(e.to_string()))?;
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
            return Err(AgentError::UnsupportedLayout { found, supported: LAYOUT_VERSION });
        }
        if application != APPLICATION_ID && (found != 0 || application != 0 || objects > 0) {
            return Err(AgentError::NotAnAgentsFile(format!("it holds {objects} table, index or trigger definitions, layout {found} and no mark of ours (application id {application}), so it was made by something else, the session log included")));
        }
        if found == 0 || (found < LAYOUT_VERSION && application == APPLICATION_ID) {
            let tx = Transaction::new(&mut conn, TransactionBehavior::Immediate).map_err(sql)?;
            if found == 0 {
                tx.execute_batch(&format!(
                    "CREATE TABLE agents (
                         id TEXT PRIMARY KEY CHECK (length(id) > 0),
                         project TEXT NOT NULL CHECK (length(project) > 0),
                         name TEXT NOT NULL CHECK (length(name) > 0),
                         backend TEXT NOT NULL CHECK (length(backend) > 0),
                         model TEXT,
                         role TEXT NOT NULL,
                         orchestrator_id TEXT REFERENCES agents(id),
                         profile TEXT,
                         tool_rules_json TEXT NOT NULL DEFAULT '{{}}',
                         UNIQUE (project, name)
                     );
                     {SKILL_TABLES}
                     PRAGMA application_id = {APPLICATION_ID};
                     PRAGMA user_version = {LAYOUT_VERSION};"
                ))
                .map_err(sql)?;
            } else {
                if found < 2 {
                    let has_profile: i64 = tx
                        .query_row("SELECT COUNT(*) FROM pragma_table_info('agents') WHERE name = 'profile'", [], |r| r.get(0))
                        .map_err(sql)?;
                    if has_profile == 0 {
                        tx.execute("ALTER TABLE agents ADD COLUMN profile TEXT", []).map_err(sql)?;
                    }
                }
                if found < 4 {
                    let has_rules: i64 = tx
                        .query_row("SELECT COUNT(*) FROM pragma_table_info('agents') WHERE name = 'tool_rules_json'", [], |r| r.get(0))
                        .map_err(sql)?;
                    if has_rules == 0 {
                        tx.execute("ALTER TABLE agents ADD COLUMN tool_rules_json TEXT NOT NULL DEFAULT '{}'", []).map_err(sql)?;
                    }
                }
                tx.execute_batch(&format!("{SKILL_TABLES} PRAGMA user_version = {LAYOUT_VERSION};")).map_err(sql)?;
            }
            tx.commit().map_err(sql)?;
        }
        conn.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(())).map_err(sql)?;
        conn.execute_batch("PRAGMA synchronous = FULL; PRAGMA foreign_keys = ON").map_err(sql)?;
        Ok(AgentStore { conn, next: AtomicU32::new(0) })
    }

    /// The journal mode, the synchronous level and whether links between agents are checked by the file itself, as this handle
    /// has them, so that a claim about durability can be tested: `("wal", 2, 1)` is write-ahead logging, every commit synced to disk,
    /// and the file's own check that an orchestrator is an agent that exists.
    pub fn settings(&self) -> Result<(String, i64, i64), AgentError> {
        let mode: String = self.conn.query_row("PRAGMA journal_mode", [], |r| r.get(0)).map_err(sql)?;
        let synchronous: i64 = self.conn.query_row("PRAGMA synchronous", [], |r| r.get(0)).map_err(sql)?;
        let foreign: i64 = self.conn.query_row("PRAGMA foreign_keys", [], |r| r.get(0)).map_err(sql)?;
        Ok((mode, synchronous, foreign))
    }

    fn new_id(&self) -> String {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        format!("a{nanos:x}-{}", self.next.fetch_add(1, Ordering::SeqCst))
    }

    /// Makes an agent. It starts answering to nobody; `set_orchestrator` says otherwise.
    pub fn create(&mut self, new: &NewAgent) -> Result<Agent, AgentError> {
        if !valid_field(&new.project) {
            return Err(AgentError::Invalid("an agent belongs to a project: the folder, 1 to 4096 bytes with no control characters or invisible formatting marks".to_string()));
        }
        let profile = check_fields(&new.name, &new.backend, &new.model, &new.role, &new.profile)?;
        let id = self.new_id();
        let result = self.conn.execute(
            "INSERT INTO agents (id, project, name, backend, model, role, orchestrator_id, profile) VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL, ?7)",
            rusqlite::params![id, new.project, new.name, new.backend, new.model, new.role, profile],
        );
        match result {
            Ok(_) => Ok(Agent { id, project: new.project.clone(), name: new.name.clone(), backend: new.backend.clone(), model: new.model.clone(), role: new.role.clone(), orchestrator_id: None, profile, tool_rules: std::collections::BTreeMap::new() }),
            Err(e) if is_name_clash(&e) => Err(AgentError::NameTaken(new.name.clone())),
            Err(e) => Err(sql(e)),
        }
    }

    /// Sets per-tool `allow` / `ask` / `deny` overrides on an existing agent.
    pub fn set_tool_rules(&mut self, id: &str, rules: std::collections::BTreeMap<String, String>) -> Result<Agent, AgentError> {
        let mut clean = std::collections::BTreeMap::new();
        for (tool, decision) in rules {
            let tool = tool.trim();
            if tool.is_empty() || tool.len() > 64 {
                return Err(AgentError::Invalid("each tool rule name must be 1 to 64 characters".to_string()));
            }
            let norm = decision.trim().to_ascii_lowercase();
            if !matches!(norm.as_str(), "allow" | "ask" | "deny") {
                return Err(AgentError::Invalid(format!("{decision:?} is not allow, ask, or deny")));
            }
            clean.insert(tool.to_string(), norm);
        }
        let json = serde_json::to_string(&clean).map_err(|e| AgentError::Invalid(e.to_string()))?;
        let changed = self.conn.execute("UPDATE agents SET tool_rules_json = ?2 WHERE id = ?1", rusqlite::params![id, json]).map_err(sql)?;
        if changed == 0 {
            return Err(AgentError::NotFound(id.to_string()));
        }
        load(&self.conn, id)?.ok_or_else(|| AgentError::NotFound(id.to_string()))
    }

    pub fn get(&self, id: &str) -> Result<Option<Agent>, AgentError> {
        load(&self.conn, id)
    }

    /// The id of every agent of every project, in the order they were made: what the connections file is kept honest against.
    pub fn ids(&self) -> Result<Vec<String>, AgentError> {
        let mut statement = self.conn.prepare("SELECT id FROM agents ORDER BY rowid").map_err(sql)?;
        let rows = statement.query_map([], |r| r.get::<_, String>(0)).map_err(sql)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(sql)
    }

    /// The agents of a project, in the order they were made.
    pub fn list(&self, project: &str) -> Result<Vec<Agent>, AgentError> {
        let mut statement = self.conn.prepare(&format!("SELECT {COLUMNS} FROM agents WHERE project = ?1 ORDER BY rowid")).map_err(sql)?;
        let rows = statement.query_map([project], row_agent).map_err(sql)?;
        rows.collect::<Result<Vec<_>, _>>().map_err(sql)
    }

    /// Replaces an agent's name, backend, model and role. Who it answers to, and who answers to it, is not touched.
    pub fn update(&mut self, id: &str, changes: &AgentChanges) -> Result<Agent, AgentError> {
        let profile = check_fields(&changes.name, &changes.backend, &changes.model, &changes.role, &changes.profile)?;
        let result = self.conn.execute(
            "UPDATE agents SET name = ?2, backend = ?3, model = ?4, role = ?5, profile = ?6 WHERE id = ?1",
            rusqlite::params![id, changes.name, changes.backend, changes.model, changes.role, profile],
        );
        match result {
            Ok(0) => Err(AgentError::NotFound(id.to_string())),
            Ok(_) => load(&self.conn, id)?.ok_or_else(|| AgentError::NotFound(id.to_string())),
            Err(e) if is_name_clash(&e) => Err(AgentError::NameTaken(changes.name.clone())),
            Err(e) => Err(sql(e)),
        }
    }

    /// Says which agent `id` answers to, or none. The rules are checked and the change made in one write transaction, so two
    /// writers cannot each make a link that is fine alone and a cycle together: the orchestrator is in the same project, is
    /// not the agent itself, and does not itself answer, through any number of agents, to the agent.
    pub fn set_orchestrator(&mut self, id: &str, orchestrator: Option<&str>) -> Result<Agent, AgentError> {
        let tx = Transaction::new(&mut self.conn, TransactionBehavior::Immediate).map_err(sql)?;
        let agent = load(&tx, id)?.ok_or_else(|| AgentError::NotFound(id.to_string()))?;
        if let Some(boss_id) = orchestrator {
            if boss_id == id {
                return Err(AgentError::Orchestrator(format!("agent {:?} cannot answer to itself", agent.name)));
            }
            let boss = load(&tx, boss_id)?.ok_or_else(|| AgentError::NotFound(boss_id.to_string()))?;
            if boss.project != agent.project {
                return Err(AgentError::Orchestrator(format!("agent {:?} is in another project than {:?}: an agent answers to one of its own project", boss.name, agent.name)));
            }
            // walk up from the orchestrator: reaching the agent means the link would close a ring
            let mut at = boss.orchestrator_id.clone();
            let mut steps = 0usize;
            while let Some(current) = at {
                if current == id {
                    return Err(AgentError::Orchestrator(format!("{:?} already answers, directly or through others, to {:?}: that would make a ring", boss.name, agent.name)));
                }
                steps += 1;
                if steps > 10_000 {
                    return Err(AgentError::Orchestrator("the chain of orchestrators has no end".to_string()));
                }
                at = load(&tx, &current)?.and_then(|a| a.orchestrator_id);
            }
        }
        tx.execute("UPDATE agents SET orchestrator_id = ?2 WHERE id = ?1", rusqlite::params![id, orchestrator]).map_err(sql)?;
        let updated = load(&tx, id)?.ok_or_else(|| AgentError::NotFound(id.to_string()))?;
        tx.commit().map_err(sql)?;
        Ok(updated)
    }

    /// Removes an agent. Refused while another agent answers to it, naming them: take them off it first.
    pub fn remove(&mut self, id: &str) -> Result<(), AgentError> {
        let tx = Transaction::new(&mut self.conn, TransactionBehavior::Immediate).map_err(sql)?;
        let agent = load(&tx, id)?.ok_or_else(|| AgentError::NotFound(id.to_string()))?;
        let answering: Vec<String> = {
            let mut statement = tx.prepare("SELECT name FROM agents WHERE orchestrator_id = ?1 ORDER BY rowid").map_err(sql)?;
            let rows = statement.query_map([id], |r| r.get::<_, String>(0)).map_err(sql)?;
            rows.collect::<Result<Vec<_>, _>>().map_err(sql)?
        };
        if !answering.is_empty() {
            return Err(AgentError::Orchestrator(format!("{:?} still has agents that answer to it ({}): change who they answer to first", agent.name, answering.join(", "))));
        }
        tx.execute("DELETE FROM agents WHERE id = ?1", [id]).map_err(sql)?;
        tx.commit().map_err(sql)?;
        Ok(())
    }

    /// The skills imported for one project, and which agent each is equipped on, in the order they were saved.
    pub fn list_skills(&self, project: &str) -> Result<SkillLibrary, AgentError> {
        if !valid_field(project) {
            return Err(AgentError::Invalid("a skill belongs to a project: the folder, 1 to 4096 bytes with no control characters or invisible formatting marks".to_string()));
        }
        let skills = query_skills(&self.conn, project)?;
        let equipped = query_equipment(&self.conn, project)?;
        Ok(SkillLibrary { skills, equipped })
    }

    /// Replaces the skills of one project, and which agent each is equipped on. An id that already belongs to another
    /// project is refused and nothing is written. Removing an agent drops its equipment; the skill stays.
    pub fn save_skills(&mut self, project: &str, drafts: &[SkillDraft], links: &[SkillLink]) -> Result<SkillLibrary, AgentError> {
        if !valid_field(project) {
            return Err(AgentError::Invalid("a skill belongs to a project: the folder, 1 to 4096 bytes with no control characters or invisible formatting marks".to_string()));
        }
        if drafts.len() > MAX_SKILLS {
            return Err(AgentError::Invalid(format!("a project holds at most {MAX_SKILLS} skills")));
        }
        let skills = normalize_skills(drafts)?;
        let equipped = normalize_links(&skills, links)?;
        let tx = Transaction::new(&mut self.conn, TransactionBehavior::Immediate).map_err(sql)?;
        for skill in &skills {
            let owner: Option<String> = tx.query_row("SELECT project FROM skills WHERE id = ?1", [&skill.id], |r| r.get(0)).optional().map_err(sql)?;
            if let Some(owner) = owner {
                if owner != project {
                    return Err(AgentError::Invalid(format!("skill {:?} already belongs to another project", skill.id)));
                }
            }
        }
        for link in &equipped {
            let owner: Option<String> = tx.query_row("SELECT project FROM agents WHERE id = ?1", [&link.agent_id], |r| r.get(0)).optional().map_err(sql)?;
            match owner {
                Some(owner) if owner == project => {}
                Some(_) => return Err(AgentError::Invalid(format!("agent {:?} is in another project", link.agent_id))),
                None => return Err(AgentError::NotFound(link.agent_id.clone())),
            }
        }
        tx.execute("DELETE FROM skills WHERE project = ?1", [project]).map_err(sql)?;
        for skill in &skills {
            tx.execute(
                "INSERT INTO skills (id, project, name, description, body) VALUES (?1, ?2, ?3, ?4, ?5)",
                rusqlite::params![skill.id, project, skill.name, skill.description, skill.body],
            )
            .map_err(sql)?;
        }
        for link in &equipped {
            tx.execute("INSERT INTO skill_equipment (agent_id, skill_id) VALUES (?1, ?2)", rusqlite::params![link.agent_id, link.skill_id]).map_err(sql)?;
        }
        tx.commit().map_err(sql)?;
        self.list_skills(project)
    }
}

const SKILL_TABLES: &str = "CREATE TABLE IF NOT EXISTS skills (
    id TEXT PRIMARY KEY CHECK (length(id) > 0),
    project TEXT NOT NULL CHECK (length(project) > 0),
    name TEXT NOT NULL CHECK (length(name) > 0),
    description TEXT NOT NULL,
    body TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS skill_equipment (
    agent_id TEXT NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
    skill_id TEXT NOT NULL REFERENCES skills(id) ON DELETE CASCADE,
    PRIMARY KEY (agent_id, skill_id)
);";

/// One imported skill. The id is the one the importer assigned, so equipping it survives a later save.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Skill {
    pub id: String,
    pub name: String,
    pub description: String,
    pub body: String,
}

/// What a save sends for one skill, before the store checks it.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
pub struct SkillDraft {
    pub id: String,
    pub name: String,
    pub description: String,
    pub body: String,
}

/// One skill equipped on one agent.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct SkillLink {
    pub agent_id: String,
    pub skill_id: String,
}

/// The skills of one project and the equipment rows that point at them.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct SkillLibrary {
    pub skills: Vec<Skill>,
    pub equipped: Vec<SkillLink>,
}

fn skill_id_ok(id: &str) -> bool {
    let bytes = id.as_bytes();
    !bytes.is_empty() && bytes.len() <= 80 && bytes[0].is_ascii_alphanumeric() && bytes.iter().all(|b| b.is_ascii_alphanumeric() || *b == b'-')
}

fn skill_line(label: &str, text: &str, max_chars: usize) -> Result<String, AgentError> {
    let text = text.trim();
    if text.is_empty() || text.chars().count() > max_chars || text.chars().any(|c| c.is_control() || crate::supervisor::engine::misleading(c)) {
        return Err(AgentError::Invalid(format!("a skill's {label} is 1 to {max_chars} characters with no control characters or invisible formatting marks")));
    }
    Ok(text.to_string())
}

fn skill_body(text: &str) -> Result<String, AgentError> {
    let text = text.trim();
    if text.is_empty() || text.chars().count() > MAX_SKILL_BODY || text.chars().any(|c| (c.is_control() && c != '\n' && c != '\t') || crate::supervisor::engine::misleading(c)) {
        return Err(AgentError::Invalid(format!("a skill's text is 1 to {MAX_SKILL_BODY} characters; a line break is kept, other control characters are not")));
    }
    Ok(text.to_string())
}

fn normalize_skills(drafts: &[SkillDraft]) -> Result<Vec<Skill>, AgentError> {
    let mut seen = std::collections::BTreeSet::new();
    let mut skills = Vec::with_capacity(drafts.len());
    for draft in drafts {
        if !skill_id_ok(&draft.id) {
            return Err(AgentError::Invalid("a skill id is 1 to 80 letters, digits and hyphens, and starts with a letter or digit".to_string()));
        }
        if !seen.insert(draft.id.clone()) {
            return Err(AgentError::Invalid(format!("skill {:?} is listed twice", draft.id)));
        }
        skills.push(Skill {
            id: draft.id.clone(),
            name: skill_line("name", &draft.name, MAX_SKILL_NAME)?,
            description: {
                let text = draft.description.trim();
                if text.chars().count() > MAX_SKILL_DESCRIPTION || text.chars().any(|c| c.is_control() || crate::supervisor::engine::misleading(c)) {
                    return Err(AgentError::Invalid(format!("a skill's description is at most {MAX_SKILL_DESCRIPTION} characters with no control characters or invisible formatting marks")));
                }
                text.to_string()
            },
            body: skill_body(&draft.body)?,
        });
    }
    Ok(skills)
}

fn normalize_links(skills: &[Skill], links: &[SkillLink]) -> Result<Vec<SkillLink>, AgentError> {
    let mut seen = std::collections::BTreeSet::new();
    let mut equipped = Vec::with_capacity(links.len());
    for link in links {
        if !skills.iter().any(|skill| skill.id == link.skill_id) {
            return Err(AgentError::Invalid(format!("skill {:?} is not one of this project's skills", link.skill_id)));
        }
        if link.agent_id.is_empty() || link.agent_id.len() > 128 {
            return Err(AgentError::Invalid("equipment names an agent by its id".to_string()));
        }
        if !seen.insert((link.agent_id.clone(), link.skill_id.clone())) {
            continue;
        }
        equipped.push(SkillLink { agent_id: link.agent_id.clone(), skill_id: link.skill_id.clone() });
    }
    Ok(equipped)
}

fn query_skills(conn: &Connection, project: &str) -> Result<Vec<Skill>, AgentError> {
    let mut statement = conn.prepare("SELECT id, name, description, body FROM skills WHERE project = ?1 ORDER BY rowid").map_err(sql)?;
    let rows = statement.query_map([project], |r| Ok(Skill { id: r.get(0)?, name: r.get(1)?, description: r.get(2)?, body: r.get(3)? })).map_err(sql)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(sql)
}

fn query_equipment(conn: &Connection, project: &str) -> Result<Vec<SkillLink>, AgentError> {
    let mut statement = conn
        .prepare("SELECT e.agent_id, e.skill_id FROM skill_equipment e JOIN skills s ON s.id = e.skill_id WHERE s.project = ?1 ORDER BY e.rowid")
        .map_err(sql)?;
    let rows = statement.query_map([project], |r| Ok(SkillLink { agent_id: r.get(0)?, skill_id: r.get(1)? })).map_err(sql)?;
    rows.collect::<Result<Vec<_>, _>>().map_err(sql)
}
