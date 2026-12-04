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
//! The writer is the approval gate (ADR 0019), through `append_many` (which `append` and `append_split` call); the shipped app
//! does not create a gate yet, so nothing in it writes to the log so far. The owner's `repair` is the other thing that changes the
//! file. `append_many` is not a Tauri command, and the command the webview reads through (`audit_log_read`, which takes a search text and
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
/// A log with less than this much room left before `MAX_LOG_BYTES` is full: `append_many` still adds what fits, the Audit page offers
/// the owner to start a new log, and `repair` does (the old log is kept whole). A log is never made larger than `MAX_LOG_BYTES`.
pub const FULL_HEADROOM_BYTES: u64 = 1024 * 1024;
/// The most records one read returns, newest first.
pub const MAX_ROWS: usize = 500;
/// The longest search text.
pub const MAX_QUERY_CHARS: usize = 200;
/// The largest `seq` a record may carry. The page reads it as a number in JavaScript, which keeps integers exactly to 2^53 - 1;
/// a larger one cannot come from a log of at most `MAX_LOG_BYTES`, so it is not a record.
pub const MAX_SEQ: u64 = (1 << 53) - 1;
/// The longest text of any one field of a record. Longer is refused, not cut.
pub const MAX_FIELD_CHARS: usize = 16 * 1024;
/// The most records one decision's detail is split into by `append_split`: with `MAX_FIELD_CHARS` that is 1 MiB of text. A
/// detail longer than that is refused whole and nothing is added, never cut.
pub const MAX_DETAIL_PARTS: usize = 64;
/// What the owner's repair says it did, in the `what` of the record it adds.
pub const REPAIR_WHAT: &str = "audit log repaired";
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
    /// The log has less than `FULL_HEADROOM_BYTES` of room left before `MAX_LOG_BYTES`: it is time to start a new one (`repair`).
    pub full: bool,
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

/// Whether a log of this many bytes has less than `FULL_HEADROOM_BYTES` of room left.
fn is_full(bytes: u64) -> bool {
    bytes.saturating_add(FULL_HEADROOM_BYTES) > MAX_LOG_BYTES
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
    let bytes_len = bytes.len() as u64;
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
    let full = is_full(bytes_len);
    Ok(AuditLogView { records: shown, total, matched, truncated, full, verification })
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

fn check_entry(entry: &NewEntry) -> Result<(), String> {
    check_field("time", &entry.at, true)?;
    check_field("who", &entry.who, true)?;
    check_field("what", &entry.what, true)?;
    check_field("scope", &entry.scope, true)?;
    check_field("decision", entry.decision.as_deref().unwrap_or(""), false)?;
    check_field("detail", entry.detail.as_deref().unwrap_or(""), false)?;
    Ok(())
}

fn chained(seq: u64, prev: &str, entry: NewEntry) -> AuditRecord {
    let hash = entry_hash(seq, &entry, prev);
    AuditRecord {
        seq,
        at: entry.at,
        who: entry.who,
        what: entry.what,
        scope: entry.scope,
        decision: entry.decision,
        detail: entry.detail,
        prev: prev.to_string(),
        hash,
    }
}

fn line_of(record: &AuditRecord) -> Result<String, String> {
    let mut line = serde_json::to_string(record).map_err(|e| format!("the record could not be written: {e}"))?;
    line.push('\n');
    Ok(line)
}

/// Adds records to the log, in order, as one write, and returns them. The log is read and checked first, and a log that
/// does not verify is not added to: a record chained onto a broken chain would look like part of it. Records are made one at
/// a time by this process; two programs writing the same log at once are not handled.
pub fn append_many(path: &Path, entries: Vec<NewEntry>) -> Result<Vec<AuditRecord>, String> {
    for entry in &entries {
        check_entry(entry)?;
    }
    let _guard = APPEND_LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let bytes = read_bytes(path).map_err(|e| format!("the audit log could not be read ({e}), so nothing was added"))?;
    let (records, verification) = check(&bytes);
    if let Some(broken) = &verification.broken {
        return Err(format!("the audit log does not verify (line {}: {}), so nothing was added", broken.line, broken.reason));
    }
    let mut seq = records.len() as u64;
    let mut prev = records.last().map(|r| r.hash.clone()).unwrap_or_else(|| GENESIS.to_string());
    let mut written: Vec<AuditRecord> = Vec::with_capacity(entries.len());
    let mut buffer = String::new();
    for entry in entries {
        let record = chained(seq, &prev, entry);
        buffer.push_str(&line_of(&record)?);
        seq += 1;
        prev = record.hash.clone();
        written.push(record);
    }
    // a log is never made larger than it can be read: one that is too large cannot be shown or repaired
    if bytes.len() as u64 + buffer.len() as u64 > MAX_LOG_BYTES {
        return Err(format!("the audit log is full ({} of the {} bytes it may have), so nothing was added; the owner starts a new log with the repair", bytes.len(), MAX_LOG_BYTES));
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("the audit folder could not be made: {e}; nothing was added"))?;
    }
    let mut file = std::fs::OpenOptions::new().create(true).append(true).open(path).map_err(|e| format!("the audit log could not be opened: {e}; nothing was added"))?;
    // one write of the whole buffer, then the disk: a record is either all there or the next read says it is not complete,
    // and the owner's repair (`repair`) sets an unfinished last line aside without losing it
    file.write_all(buffer.as_bytes()).map_err(|e| format!("the record could not be written: {e}"))?;
    file.sync_all().map_err(|e| format!("the record could not be made durable: {e}"))?;
    Ok(written)
}

/// Adds a record to the log and returns it. A field longer than `MAX_FIELD_CHARS` is refused, not cut; `append_split` is for
/// a detail that may be longer.
pub fn append(path: &Path, entry: NewEntry) -> Result<AuditRecord, String> {
    let mut written = append_many(path, vec![entry])?;
    Ok(written.remove(0))
}

/// Adds one decision whose detail may be longer than a field allows. A detail within `MAX_FIELD_CHARS` is one record, as
/// `append` makes it. A longer one becomes numbered records, "what (part i of n)", written together as one write: each
/// part's detail is a piece of at most `MAX_FIELD_CHARS` characters (cut between characters, never inside one), the pieces
/// joined are the detail whole, and the decision is stated on the first part only, so that one decision is one decision.
/// More than `MAX_DETAIL_PARTS` parts is refused whole, and nothing is added.
pub fn append_split(path: &Path, entry: NewEntry) -> Result<Vec<AuditRecord>, String> {
    let Some(detail) = entry.detail.as_deref().filter(|d| d.chars().count() > MAX_FIELD_CHARS) else {
        return append_many(path, vec![entry]);
    };
    let total = detail.chars().count();
    let most = MAX_DETAIL_PARTS * MAX_FIELD_CHARS;
    if total > most {
        return Err(format!("the record's detail is longer than {most} characters, so nothing was added"));
    }
    let mut pieces: Vec<String> = Vec::new();
    let mut piece = String::new();
    let mut count = 0usize;
    for ch in detail.chars() {
        piece.push(ch);
        count += 1;
        if count == MAX_FIELD_CHARS {
            pieces.push(std::mem::take(&mut piece));
            count = 0;
        }
    }
    if !piece.is_empty() {
        pieces.push(piece);
    }
    let parts = pieces.len();
    let entries = pieces
        .into_iter()
        .enumerate()
        .map(|(index, piece)| NewEntry {
            at: entry.at.clone(),
            who: entry.who.clone(),
            what: format!("{} (part {} of {parts})", entry.what, index + 1),
            scope: entry.scope.clone(),
            decision: if index == 0 { entry.decision.clone() } else { None },
            detail: Some(piece),
        })
        .collect();
    append_many(path, entries)
}

/// What the repair found and did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum RepairKind {
    /// The last line had no line ending and everything before it verified: the line was set aside and the chain goes on.
    UnfinishedLine,
    /// The chain failed somewhere else: the whole log was kept and a new one started.
    BrokenChain,
    /// The log verified but had less than `FULL_HEADROOM_BYTES` of room left: the whole log was kept and a new one started.
    FullLog,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Repair {
    pub kind: RepairKind,
    /// The name, in the log's folder, of the file that holds what was set aside or kept.
    pub kept_file: String,
    pub kept_bytes: u64,
    pub kept_sha256: String,
    /// The record the repair added: the last of the old chain, or the first of the new one.
    pub record: AuditRecord,
}

fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Writes `bytes` to a file that is not there yet. A file already there with the same content is the same evidence kept
/// before, and is left; any other file or folder in its place is an error, and is never overwritten.
fn keep_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    match std::fs::metadata(path) {
        // only a file of the very length, which is then read, can be the same evidence: nothing larger is read here
        Ok(meta) if meta.is_file() && meta.len() == bytes.len() as u64 => match std::fs::read(path) {
            Ok(existing) if existing == bytes => return Ok(()),
            Ok(_) => return Err(format!("a file named {name} is already there with other content, so nothing was changed")),
            Err(e) => return Err(format!("{name} could not be read to compare it ({e}), so nothing was changed")),
        },
        Ok(meta) if meta.is_file() => return Err(format!("a file named {name} is already there with other content, so nothing was changed")),
        Ok(_) => return Err(format!("{name} is not a file, so nothing was changed")),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(format!("{name} could not be used to keep what was set aside ({e}), so nothing was changed")),
    }
    // written beside and renamed into place, so that a stop in the middle never leaves a short file under the name that later
    // repairs would refuse to replace; a half-made file of an earlier try is written over
    let temporary = path.with_file_name(format!("{name}.keeping"));
    let result = (|| -> std::io::Result<()> {
        let mut file = std::fs::File::create(&temporary)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&temporary, path)
    })();
    result.map_err(|e| {
        let _ = std::fs::remove_file(&temporary);
        format!("{name} could not be written ({e}), so nothing was changed")
    })
}

/// Puts `bytes` in place of the log in one step: a new file beside it is written and made durable, then renamed over it, so
/// that the log is the old one or the new one and never half of either.
fn replace_log(path: &Path, bytes: &[u8]) -> Result<(), String> {
    replace_log_with(path, bytes, |from, to| std::fs::rename(from, to))
}

/// `replace_log`, given the rename that puts the new file in place, so that its failure can be tested (a rename that cannot
/// be made is an error, the old log stays, and the new file beside it is removed).
pub fn replace_log_with(path: &Path, bytes: &[u8], rename: impl Fn(&Path, &Path) -> std::io::Result<()>) -> Result<(), String> {
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let temporary = path.with_file_name(format!("{name}.repairing"));
    let result = (|| -> std::io::Result<()> {
        let mut file = std::fs::File::create(&temporary)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        rename(&temporary, path)
    })();
    result.map_err(|e| {
        let _ = std::fs::remove_file(&temporary);
        format!("the audit log could not be replaced ({e}), so nothing was changed")
    })
}

/// The length of the complete lines, when the log ends in a line with no line ending and the lines before it verify: the
/// one thing a stop in the middle of a write can leave. None for any other state.
fn complete_prefix(bytes: &[u8]) -> Option<usize> {
    if bytes.last() == Some(&b'\n') {
        return None;
    }
    let cut = bytes.iter().rposition(|b| *b == b'\n').map_or(0, |p| p + 1);
    check(&bytes[..cut]).1.ok.then_some(cut)
}

/// The owner's repair of a log that does not verify. It never makes a break disappear:
/// - An unfinished last line (and nothing wrong before it) is set aside whole in `audit.unfinished-<sha256>.part` beside the
///   log. The records before it are left as they were, and one record is added after them saying what was set aside, so that
///   the chain verifies again and the repair is in it.
/// - Any other break keeps the whole log, byte for byte, in `audit.broken-<sha256>.jsonl` beside the new one, which starts
///   with one record: where the old one failed, its length and its hash, and the file it was kept in. The kept log is still
///   readable and still shows its break.
///
/// What is kept is written and made durable before the log is replaced, and the log is replaced in one step, so a repair that
/// fails leaves the log as it was and can be run again. A file of the same name with other content is never overwritten.
/// - **A log that verifies but is nearly full** (`FULL_HEADROOM_BYTES` of room left or less) is kept whole in `audit.full-<sha256>.jsonl`, and a
///   new log starts the same way.
///
/// A log that verifies and has room is not repaired. This is an owner's action: the command that calls it takes no path.
pub fn repair(path: &Path, at: &str) -> Result<Repair, String> {
    if at.trim().is_empty() {
        return Err("the repair has no time, so nothing was changed".into());
    }
    let _guard = APPEND_LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let bytes = read_bytes(path).map_err(|e| format!("the audit log could not be read ({e}), so nothing was changed"))?;
    let (records, verification) = check(&bytes);
    let broken = verification.broken;
    if broken.is_none() {
        if bytes.is_empty() {
            return Err("there is no audit log, so there is nothing to repair".into());
        }
        if !is_full(bytes.len() as u64) {
            return Err("the audit log verifies and has room, so there is nothing to repair".into());
        }
    }
    let folder = path.parent().ok_or_else(|| "the audit log has no folder, so nothing was changed".to_string())?;
    let entry = |detail: String| NewEntry { at: at.to_string(), who: "owner".into(), what: REPAIR_WHAT.into(), scope: "audit log".into(), decision: None, detail: Some(detail) };

    if let Some(cut) = complete_prefix(&bytes).filter(|_| broken.is_some()) {
        let partial = &bytes[cut..];
        let sha = sha256_hex(partial);
        let kept_file = format!("audit.unfinished-{}.part", &sha[..16]);
        let (before, _) = check(&bytes[..cut]);
        let prev = before.last().map(|r| r.hash.clone()).unwrap_or_else(|| GENESIS.to_string());
        let detail = format!(
            "an unfinished last line of {} bytes (sha256 {sha}) was set aside whole in the file {kept_file}; the {} records before it verify and were left as they were",
            partial.len(),
            before.len()
        );
        let record = chained(before.len() as u64, &prev, entry(detail));
        let mut content = bytes[..cut].to_vec();
        content.extend_from_slice(line_of(&record)?.as_bytes());
        // the repair must not make the log larger than it can be read: if the record would not fit after the records that are
        // there, the whole log is kept and a new one started instead (below), as for any other break
        if content.len() as u64 <= MAX_LOG_BYTES {
            keep_file(&folder.join(&kept_file), partial)?;
            replace_log(path, &content)?;
            return Ok(Repair { kind: RepairKind::UnfinishedLine, kept_file, kept_bytes: partial.len() as u64, kept_sha256: sha, record });
        }
    }

    let sha = sha256_hex(&bytes);
    let (kind, kept_file, cause) = match &broken {
        Some(broken) => (RepairKind::BrokenChain, format!("audit.broken-{}.jsonl", &sha[..16]), format!("the log did not verify at line {} ({})", broken.line, broken.reason)),
        None => (RepairKind::FullLog, format!("audit.full-{}.jsonl", &sha[..16]), format!("the log verified and was full ({} of the {} bytes it may have)", bytes.len(), MAX_LOG_BYTES)),
    };
    keep_file(&folder.join(&kept_file), &bytes)?;
    let detail = format!(
        "{cause}; the whole log, {} bytes with {} lines read as records (sha256 {sha}), was kept as the file {kept_file}, and this is the first record of a new log",
        bytes.len(),
        records.len()
    );
    let record = chained(0, GENESIS, entry(detail));
    replace_log(path, line_of(&record)?.as_bytes())?;
    Ok(Repair { kind, kept_file, kept_bytes: bytes.len() as u64, kept_sha256: sha, record })
}

/// A time as RFC 3339 in UTC, to the second, from seconds since 1970 (the days are counted by the proleptic Gregorian
/// calendar, Howard Hinnant's `civil_from_days`).
pub fn rfc3339_utc(epoch_secs: u64) -> String {
    let days = (epoch_secs / 86_400) as i64;
    let rest = epoch_secs % 86_400;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z", rest / 3_600, rest % 3_600 / 60, rest % 60)
}

/// The time now, as `rfc3339_utc` gives it.
pub fn now_rfc3339() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    rfc3339_utc(SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0))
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

/// The owner's repair of a log that does not verify (see `repair`). The webview sends nothing: not a path, not a time. It is
/// the owner's command, called from the audit page behind a confirmation, and no backend or agent tool reaches it.
#[tauri::command]
pub async fn audit_log_repair(app: tauri::AppHandle) -> Result<Repair, String> {
    use tauri::Manager;
    let dir = app.path().app_data_dir().map_err(|e| format!("the app's data directory could not be found: {e}"))?;
    let at = now_rfc3339();
    tauri::async_runtime::spawn_blocking(move || repair(&log_path(&dir), &at))
        .await
        .map_err(|e| format!("repairing the audit log did not finish: {e}"))?
}
