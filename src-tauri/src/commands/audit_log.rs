//! Dream Command's own audit log (work order 504186fe; spec FR-009 and SC-003; ADR 0007 and ADR 0015).
//!
//! Every policy change and approval decision is meant to be written here, with who, what, scope and time, and read back by
//! the audit page. The log is a file of one JSON record per line, in the app's own data directory, and it is
//! **hash-chained**: each record carries the hash of the record before it and its own hash over everything it says, so a
//! record that is deleted from the middle, changed or moved shows as a break at the first record that no longer follows.
//!
//! What the chain shows, and what it does not:
//! - It shows that nothing was removed from the middle, changed or reordered, to the first break.
//! - It cannot show that the newest records were not removed: the end of a chain has nothing after it to disagree. The
//!   view says so (`newest_records_checked` is false), and the page says it in words.
//! - It is not a signature. Someone who can write the file and knows the hash can rewrite the whole log. It is evidence
//!   against accident and careless edits, not against an owner who means to hide something from themselves.
//! - It vouches for the values in the records, not for their bytes: spacing in a line can change without a break.
//! - Nothing in this module redacts: what a record says is what its writer gave. Redacting secrets is the writer's job
//!   (ADR 0007), and the page shows every field as text.
//!
//! Nothing writes to the log yet: the approval gate and the policy store that will are later work. `append` exists so that
//! the format and the checks are tested now, against a writer, and so the first real writer has one function to call.
//! It is not a Tauri command, and the command the webview reads through (`audit_log_read`, which takes a search text and
//! no path) writes nothing. That is all this module can promise about the webview: the file is in the app's data
//! directory, where the file commands and the terminal (ADR 0013 and 0014) reach any file the user can, so a script in the
//! webview could rewrite the whole log with a new chain and the check would pass. See ADR 0015.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// The `prev` of the first record: sixty-four zeros.
pub const GENESIS: &str = "0000000000000000000000000000000000000000000000000000000000000000";
/// The most of the log that is read. A log that is larger is an error, never a verified beginning of one.
pub const MAX_LOG_BYTES: u64 = 64 * 1024 * 1024;
/// The most records one read returns, newest first.
pub const MAX_ROWS: usize = 500;
/// The longest search text.
pub const MAX_QUERY_CHARS: usize = 200;
/// The largest `seq` a record may carry. The page reads it as a number in JavaScript, which keeps integers exactly to 2^53 - 1;
/// a larger one cannot come from a log of at most `MAX_LOG_BYTES`, so it is not a record.
pub const MAX_SEQ: u64 = (1 << 53) - 1;
/// The longest text of any one field of a record. Longer is refused, not cut.
pub const MAX_FIELD_CHARS: usize = 16 * 1024;
/// Records are made one at a time by this process: the chain is one sequence, so two writers must not interleave.
static APPEND_LOCK: Mutex<()> = Mutex::new(());

/// What a writer says. The sequence number and the hashes are made here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewEntry {
    /// When it happened, as the writer gives it (RFC 3339, UTC).
    pub at: String,
    /// Who did it: the owner, or an agent.
    pub who: String,
    /// What it was: a policy change, an approval decision.
    pub what: String,
    /// What it applied to: a session, a project, the user.
    pub scope: String,
    /// The decision (allow, ask, deny), when there is one.
    pub decision: Option<String>,
    /// Anything else worth keeping.
    pub detail: Option<String>,
}

/// A record as it is stored: one line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AuditRecord {
    pub seq: u64,
    pub at: String,
    pub who: String,
    pub what: String,
    pub scope: String,
    #[serde(default)]
    pub decision: Option<String>,
    #[serde(default)]
    pub detail: Option<String>,
    pub prev: String,
    pub hash: String,
}

/// A record and whether the chain vouches for it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ViewedRecord {
    #[serde(flatten)]
    pub record: AuditRecord,
    /// True for a record before the first break. After a break nothing is vouched for.
    pub verified: bool,
}

/// Where the chain first fails.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ChainBreak {
    /// The line of the file, counted from 1.
    pub line: u64,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Verification {
    /// True when no break was found.
    pub ok: bool,
    /// How many lines are records.
    pub records: u64,
    /// How many of them come before the first break.
    pub verified: u64,
    /// Lines that are not records at all: they are counted, and not shown.
    pub unreadable_lines: u64,
    pub broken: Option<ChainBreak>,
    /// Always false: a chain cannot show that its newest records were not removed. A field of the data and not only a
    /// sentence, so that the page cannot forget to say it, and so that a later anchor outside the file can set it.
    pub newest_records_checked: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditLogView {
    /// The records that match the search, newest first, at most `MAX_ROWS`.
    pub records: Vec<ViewedRecord>,
    /// How many records the log has.
    pub total: u64,
    /// How many of them match the search (all of them, without one).
    pub matched: u64,
    /// More matched than are in `records`.
    pub truncated: bool,
    /// Of the whole log, whatever was searched for.
    pub verification: Verification,
}

fn push_field(hasher: &mut Sha256, text: &str) {
    hasher.update((text.len() as u64).to_be_bytes());
    hasher.update(text.as_bytes());
}

fn push_optional(hasher: &mut Sha256, text: &Option<String>) {
    match text {
        // eight 0xFF bytes: absent is not the same as empty
        None => hasher.update([0xff; 8]),
        Some(text) => push_field(hasher, text),
    }
}

/// The hash of a record: SHA-256 over a fixed tag, then the sequence number as text, the time, who, what, scope, the
/// decision, the detail and the previous hash, each as its length (eight bytes, big-endian) and its bytes, so that no field
/// can run into the next. An absent decision or detail is eight 0xFF bytes. The independent script that made the test's
/// expected values is the definition's second statement.
pub fn entry_hash(seq: u64, entry: &NewEntry, prev: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"dream-command-audit-v1\n");
    push_field(&mut hasher, &seq.to_string());
    push_field(&mut hasher, &entry.at);
    push_field(&mut hasher, &entry.who);
    push_field(&mut hasher, &entry.what);
    push_field(&mut hasher, &entry.scope);
    push_optional(&mut hasher, &entry.decision);
    push_optional(&mut hasher, &entry.detail);
    push_field(&mut hasher, prev);
    let digest = hasher.finalize();
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn as_entry(record: &AuditRecord) -> NewEntry {
    NewEntry {
        at: record.at.clone(),
        who: record.who.clone(),
        what: record.what.clone(),
        scope: record.scope.clone(),
        decision: record.decision.clone(),
        detail: record.detail.clone(),
    }
}

fn is_hash(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// The log's records and where its chain first fails, from the bytes of the file. Pure: it reads nothing and writes nothing.
pub fn check(bytes: &[u8]) -> (Vec<AuditRecord>, Verification) {
    let mut records: Vec<AuditRecord> = Vec::new();
    let mut broken: Option<ChainBreak> = None;
    let mut verified: u64 = 0;
    let mut unreadable: u64 = 0;
    let mut last_hash = GENESIS.to_string();

    // splitting on line endings leaves a last piece after the final one: empty when the file ends with a line ending, and
    // then it is not a line; otherwise it is a last line that was never finished, whatever it says
    let mut lines: Vec<&[u8]> = bytes.split(|b| *b == b'\n').collect();
    let unfinished = match lines.last() {
        Some([]) => {
            lines.pop();
            false
        }
        Some(_) => true,
        None => false,
    };
    let last_index = lines.len().saturating_sub(1);
    for (index, line) in lines.iter().enumerate() {
        let number = index as u64 + 1;
        let parsed = std::str::from_utf8(line)
            .ok()
            .and_then(|text| serde_json::from_str::<AuditRecord>(text).ok())
            .filter(|record| is_hash(&record.prev) && is_hash(&record.hash) && record.seq <= MAX_SEQ);
        let Some(record) = parsed else {
            unreadable += 1;
            if broken.is_none() {
                broken = Some(ChainBreak { line: number, reason: "this line is not a valid record".into() });
            }
            continue;
        };
        if broken.is_none() {
            let expected = verified;
            let reason = if unfinished && index == last_index {
                Some("the last record is not complete (it has no line ending): the app may have stopped while writing it".to_string())
            } else if record.seq != expected {
                Some(format!("records are missing or reordered here: record {expected} was expected, and this is record {}", record.seq))
            } else if record.prev != last_hash {
                Some("this record does not follow the one before it: it names a different record as its previous one".to_string())
            } else if entry_hash(record.seq, &as_entry(&record), &record.prev) != record.hash {
                Some("this record was changed: what it says does not match its hash".to_string())
            } else {
                None
            };
            match reason {
                Some(reason) => broken = Some(ChainBreak { line: number, reason }),
                None => {
                    verified += 1;
                    last_hash = record.hash.clone();
                }
            }
        }
        records.push(record);
    }
    // an unfinished last line that did not parse was counted above as unreadable, and says why in its own words
    if unfinished {
        if let Some(b) = broken.as_mut() {
            if b.line == lines.len() as u64 {
                b.reason = "the last record is not complete (it has no line ending): the app may have stopped while writing it".into();
            }
        }
    }
    let verification = Verification {
        ok: broken.is_none(),
        records: records.len() as u64,
        verified,
        unreadable_lines: unreadable,
        broken,
        newest_records_checked: false,
    };
    (records, verification)
}

/// Where the log is, in the app's data directory.
pub fn log_path(app_data_dir: &Path) -> PathBuf {
    app_data_dir.join("audit").join("audit.jsonl")
}

/// The log's bytes: none when it does not exist yet, an error when it cannot be read or is too large to be read whole. An
/// error says only what is wrong: the caller names the log, so that the owner is not told twice what was being read.
fn read_bytes(path: &Path) -> Result<Vec<u8>, String> {
    read_bytes_given(path, std::fs::metadata(path))
}

/// `read_bytes`, given what asking about the file's metadata answered, so that every answer can be tested, including the
/// ones a test cannot make a real file give (a folder the user may not search): only "not found" is an empty log, and any
/// other failure to ask is an error, never an empty log.
pub fn read_bytes_given(path: &Path, metadata: std::io::Result<std::fs::Metadata>) -> Result<Vec<u8>, String> {
    match metadata {
        Ok(meta) if meta.is_file() => {
            if meta.len() > MAX_LOG_BYTES {
                return Err(format!(
                    "it is too large to read whole ({} MiB; the limit is {} MiB), so it is not shown as verified",
                    meta.len() / (1024 * 1024),
                    MAX_LOG_BYTES / (1024 * 1024)
                ));
            }
        }
        Ok(_) => return Err("its place holds something that is not a file".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.to_string()),
    }
    // The size above was read before this read: a file can grow in between, and some files report a length that is not
    // their content. So the read itself stops one byte past the limit, and a log that reaches it is too large.
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    read_limited(file, MAX_LOG_BYTES)
}

/// All of `source`, if it has at most `limit` bytes; an error saying it is too large if it has more. Reads at most one byte
/// past the limit, whatever the source says about its own length.
pub fn read_limited(source: impl std::io::Read, limit: u64) -> Result<Vec<u8>, String> {
    use std::io::Read;
    let mut bytes = Vec::new();
    source.take(limit.saturating_add(1)).read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    if bytes.len() as u64 > limit {
        return Err(format!(
            "it is too large to read whole (more than {} MiB), so it is not shown as verified",
            limit / (1024 * 1024)
        ));
    }
    Ok(bytes)
}

fn matches(record: &AuditRecord, needle: &str) -> bool {
    let has = |text: &str| text.to_lowercase().contains(needle);
    has(&record.at)
        || has(&record.who)
        || has(&record.what)
        || has(&record.scope)
        || record.decision.as_deref().is_some_and(has)
        || record.detail.as_deref().is_some_and(has)
}

/// The log as the page shows it: the records that match `query` (in the time, who, what, scope, decision or detail,
/// without regard to case, the text taken literally), newest first, at most `MAX_ROWS`, and the check of the whole log whether or not anything matched.
pub fn read_log(path: &Path, query: Option<&str>) -> Result<AuditLogView, String> {
    let needle = query.map(str::trim).filter(|q| !q.is_empty());
    if let Some(q) = needle {
        if q.chars().count() > MAX_QUERY_CHARS {
            return Err(format!("the search text is too long (at most {MAX_QUERY_CHARS} characters)"));
        }
    }
    let needle = needle.map(str::to_lowercase);
    let bytes = read_bytes(path)?;
    let (records, verification) = check(&bytes);
    let total = records.len() as u64;
    let verified = verification.verified as usize;
    let mut shown: Vec<ViewedRecord> = records
        .into_iter()
        .enumerate()
        .filter(|(_, record)| needle.as_deref().map_or(true, |n| matches(record, n)))
        .map(|(index, record)| ViewedRecord { record, verified: index < verified })
        .collect();
    let matched = shown.len() as u64;
    shown.reverse();
    let truncated = shown.len() > MAX_ROWS;
    shown.truncate(MAX_ROWS);
    Ok(AuditLogView { records: shown, total, matched, truncated, verification })
}

fn check_field(name: &str, text: &str, required: bool) -> Result<(), String> {
    if required && text.trim().is_empty() {
        return Err(format!("the record has no {name}, so nothing was added"));
    }
    if text.chars().count() > MAX_FIELD_CHARS {
        return Err(format!("the record's {name} is longer than {MAX_FIELD_CHARS} characters, so nothing was added"));
    }
    Ok(())
}

/// Adds a record to the log and returns it. The log is read and checked first, and a log that does not verify is not
/// added to: a record chained onto a broken chain would look like part of it. Records are made one at a time by this
/// process; two programs writing the same log at once are not handled.
pub fn append(path: &Path, entry: NewEntry) -> Result<AuditRecord, String> {
    check_field("time", &entry.at, true)?;
    check_field("who", &entry.who, true)?;
    check_field("what", &entry.what, true)?;
    check_field("scope", &entry.scope, true)?;
    check_field("decision", entry.decision.as_deref().unwrap_or(""), false)?;
    check_field("detail", entry.detail.as_deref().unwrap_or(""), false)?;

    let _guard = APPEND_LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let bytes = read_bytes(path).map_err(|e| format!("the audit log could not be read ({e}), so nothing was added"))?;
    let (records, verification) = check(&bytes);
    if let Some(broken) = &verification.broken {
        return Err(format!("the audit log does not verify (line {}: {}), so nothing was added", broken.line, broken.reason));
    }
    let seq = records.len() as u64;
    let prev = records.last().map(|r| r.hash.clone()).unwrap_or_else(|| GENESIS.to_string());
    let hash = entry_hash(seq, &entry, &prev);
    let record = AuditRecord { seq, at: entry.at, who: entry.who, what: entry.what, scope: entry.scope, decision: entry.decision, detail: entry.detail, prev, hash };
    let mut line = serde_json::to_string(&record).map_err(|e| format!("the record could not be written: {e}"))?;
    line.push('\n');
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("the audit folder could not be made: {e}; nothing was added"))?;
    }
    let mut file = std::fs::OpenOptions::new().create(true).append(true).open(path).map_err(|e| format!("the audit log could not be opened: {e}; nothing was added"))?;
    // one write of the whole line, then the disk: a record is either all there or the next read says it is not complete
    file.write_all(line.as_bytes()).map_err(|e| format!("the record could not be written: {e}"))?;
    file.sync_all().map_err(|e| format!("the record could not be made durable: {e}"))?;
    Ok(record)
}

/// The audit page's one read. The webview sends a search text and nothing else: where the log is, is not its to say.
/// It is `async` and runs on a worker thread: reading and checking a log of tens of megabytes must not freeze the window.
#[tauri::command]
pub async fn audit_log_read(app: tauri::AppHandle, query: Option<String>) -> Result<AuditLogView, String> {
    use tauri::Manager;
    let dir = app.path().app_data_dir().map_err(|e| format!("the app's data directory could not be found: {e}"))?;
    tauri::async_runtime::spawn_blocking(move || read_log(&log_path(&dir), query.as_deref()))
        .await
        .map_err(|e| format!("reading the audit log did not finish: {e}"))?
}
