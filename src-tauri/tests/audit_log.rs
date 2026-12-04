// Tests of Dream Command's own hash-chained audit log (work order 504186fe, spec FR-009 and SC-003, ADR 0007 and 0015).
// They drive the functions the Tauri command calls, against real files in a temporary directory. The expected hashes
// were computed by an independent script (known_answer.py in the evidence folder), not by this crate.
use std::path::{Path, PathBuf};

use dream_command_lib::commands::audit_log::{
    append, check, entry_hash, log_path, read_bytes_given, read_limited, read_log, AuditLogView, NewEntry, GENESIS, MAX_LOG_BYTES, MAX_QUERY_CHARS, MAX_ROWS, MAX_SEQ,
};

struct Dir(PathBuf);

impl Dir {
    fn new(tag: &str) -> Dir {
        let dir = std::env::temp_dir().join(format!("audit-log-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Dir(dir)
    }

    fn log(&self) -> PathBuf {
        self.0.join("audit").join("audit.jsonl")
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn entry(n: u32) -> NewEntry {
    NewEntry {
        at: format!("2026-11-19T12:{:02}:00Z", n % 60),
        who: if n % 2 == 0 { "owner".into() } else { "agent:main".into() },
        what: if n % 3 == 0 { "policy.change".into() } else { "approval.decision".into() },
        scope: format!("project:demo-{n}"),
        decision: Some(if n % 2 == 0 { "deny".into() } else { "allow".into() }),
        detail: if n % 4 == 0 { None } else { Some(format!("detail number {n}")) },
    }
}

/// A log of `count` records, made by the real `append`.
fn log_of(dir: &Dir, count: u32) -> PathBuf {
    let path = dir.log();
    for n in 0..count {
        append(&path, entry(n)).expect("append");
    }
    path
}

fn lines_of(path: &Path) -> Vec<String> {
    std::fs::read_to_string(path).unwrap().lines().map(str::to_string).collect()
}

fn write_lines(path: &Path, lines: &[String]) {
    let mut text = lines.join("\n");
    text.push('\n');
    std::fs::write(path, text).unwrap();
}

fn view(path: &Path) -> AuditLogView {
    read_log(path, None).expect("read")
}

fn broken_at(v: &AuditLogView) -> (u64, String) {
    let b = v.verification.broken.as_ref().unwrap_or_else(|| panic!("the chain did not break: {:?}", v.verification));
    (b.line, b.reason.clone())
}

// ---- the hash ----------------------------------------------------------------------------------------

#[test]
fn the_hash_matches_an_independent_computation() {
    let first = NewEntry { at: "2026-11-19T12:00:00Z".into(), who: "owner".into(), what: "policy.change".into(), scope: "project:demo".into(), decision: Some("deny".into()), detail: None };
    let a = entry_hash(0, &first, GENESIS);
    assert_eq!(a, "fdd7f830790baafc8918029e528db1b73c08d272bce984c1a18919dc278d4619");
    let second = NewEntry {
        at: "2026-11-19T12:05:00Z".into(),
        who: "agent:main".into(),
        what: "approval.decision".into(),
        scope: "session".into(),
        decision: Some("allow".into()),
        detail: Some("run cargo test é ü — \"quoted\"".into()),
    };
    assert_eq!(entry_hash(1, &second, &a), "28db15d0b802b09883da2569a44816bbf221e46c430af8b413692119f81755a4");
    // an absent decision and detail are not the same as empty ones
    let empty = NewEntry { decision: Some(String::new()), detail: Some(String::new()), ..first };
    assert_eq!(entry_hash(0, &empty, GENESIS), "ff7c28f7d4c1bfd8e18040273e350d067ad646cb4e57d12fdfffa3585664b04a");
    assert_ne!(entry_hash(0, &empty, GENESIS), a);
}

#[test]
fn every_field_the_hash_covers_changes_it() {
    let base = entry(1);
    let h = entry_hash(5, &base, GENESIS);
    let others = [
        entry_hash(6, &base, GENESIS),
        entry_hash(5, &NewEntry { at: "2026-11-19T12:59:59Z".into(), ..entry(1) }, GENESIS),
        entry_hash(5, &NewEntry { who: "agent:other".into(), ..entry(1) }, GENESIS),
        entry_hash(5, &NewEntry { what: "policy.change".into(), ..entry(1) }, GENESIS),
        entry_hash(5, &NewEntry { scope: "user".into(), ..entry(1) }, GENESIS),
        entry_hash(5, &NewEntry { decision: Some("ask".into()), ..entry(1) }, GENESIS),
        entry_hash(5, &NewEntry { decision: None, ..entry(1) }, GENESIS),
        entry_hash(5, &NewEntry { detail: Some("changed".into()), ..entry(1) }, GENESIS),
        entry_hash(5, &base, &"1".repeat(64)),
    ];
    for other in &others {
        assert_ne!(&h, other);
    }
    // the fields cannot run into each other: moving text from one to the next is a different record
    let a = NewEntry { who: "ab".into(), what: "c".into(), ..entry(1) };
    let b = NewEntry { who: "a".into(), what: "bc".into(), ..entry(1) };
    assert_ne!(entry_hash(0, &a, GENESIS), entry_hash(0, &b, GENESIS));
}

// ---- writing and reading a log that is whole ------------------------------------------------------------

#[test]
fn appended_records_form_a_chain_that_verifies() {
    let dir = Dir::new("chain");
    let path = log_of(&dir, 4);
    let lines = lines_of(&path);
    assert_eq!(lines.len(), 4);
    let v = view(&path);
    assert!(v.verification.ok, "{:?}", v.verification);
    assert_eq!((v.verification.records, v.verification.verified, v.verification.unreadable_lines), (4, 4, 0));
    assert!(v.verification.broken.is_none());
    // newest first, each one verified, each one linked to the one before it
    let seqs: Vec<u64> = v.records.iter().map(|r| r.record.seq).collect();
    assert_eq!(seqs, vec![3, 2, 1, 0]);
    assert!(v.records.iter().all(|r| r.verified));
    assert_eq!(v.records[3].record.prev, GENESIS);
    assert_eq!(v.records[2].record.prev, v.records[3].record.hash);
    assert_eq!((v.total, v.matched, v.truncated), (4, 4, false));
    // the record is what was written, and its hash is the one the function computes
    let first = &v.records[3].record;
    assert_eq!((first.who.as_str(), first.what.as_str(), first.decision.as_deref(), first.detail.as_deref()), ("owner", "policy.change", Some("deny"), None));
    assert_eq!(first.hash, entry_hash(0, &entry(0), GENESIS));
    assert!(std::fs::read(&path).unwrap().ends_with(b"\n"));
}

#[test]
fn a_log_that_does_not_exist_yet_has_no_records_and_nothing_wrong() {
    let dir = Dir::new("missing");
    let v = view(&dir.log());
    assert!(v.verification.ok);
    assert_eq!((v.total, v.matched, v.verification.records), (0, 0, 0));
    assert!(v.records.is_empty());
    // an empty file is the same
    std::fs::create_dir_all(dir.log().parent().unwrap()).unwrap();
    std::fs::write(dir.log(), "").unwrap();
    let v = view(&dir.log());
    assert!(v.verification.ok && v.records.is_empty());
}

#[test]
fn the_log_lives_in_an_audit_folder_of_the_app_data_directory() {
    assert_eq!(log_path(Path::new("data")), Path::new("data").join("audit").join("audit.jsonl"));
}

// ---- what breaks the chain ------------------------------------------------------------------------------

#[test]
fn a_deleted_middle_record_breaks_the_chain_at_the_record_after_it() {
    // spec SC-003: a test deletes a middle record and the chain check fails
    let dir = Dir::new("deleted");
    let path = log_of(&dir, 5);
    let mut lines = lines_of(&path);
    lines.remove(2);
    write_lines(&path, &lines);
    let v = view(&path);
    assert!(!v.verification.ok);
    let (line, reason) = broken_at(&v);
    assert_eq!(line, 3, "the record that followed the deleted one is where it shows");
    assert!(reason.contains("missing") || reason.contains("reordered"), "{reason}");
    assert_eq!((v.verification.records, v.verification.verified), (4, 2));
    // the records are still shown, and the ones the chain no longer vouches for say so
    let verified: Vec<(u64, bool)> = v.records.iter().map(|r| (r.record.seq, r.verified)).collect();
    assert_eq!(verified, vec![(4, false), (3, false), (1, true), (0, true)]);
}

#[test]
fn a_changed_record_breaks_the_chain_at_that_record() {
    let dir = Dir::new("changed");
    let path = log_of(&dir, 4);
    let mut lines = lines_of(&path);
    lines[1] = lines[1].replace("agent:main", "owner");
    write_lines(&path, &lines);
    let v = view(&path);
    let (line, reason) = broken_at(&v);
    assert_eq!(line, 2);
    assert!(reason.contains("changed"), "{reason}");
    assert_eq!(v.verification.verified, 1);
}

#[test]
fn a_changed_record_with_its_own_hash_made_again_breaks_the_chain_at_the_next_record() {
    // someone who knows the hash can make the changed record consistent; the record after it still names the old hash
    let dir = Dir::new("forged");
    let path = log_of(&dir, 4);
    let mut lines = lines_of(&path);
    let mut forged: serde_json::Value = serde_json::from_str(&lines[1]).unwrap();
    forged["who"] = "someone else".into();
    let entry = NewEntry { at: forged["at"].as_str().unwrap().into(), who: "someone else".into(), what: forged["what"].as_str().unwrap().into(), scope: forged["scope"].as_str().unwrap().into(), decision: forged["decision"].as_str().map(str::to_string), detail: forged["detail"].as_str().map(str::to_string) };
    forged["hash"] = entry_hash(1, &entry, forged["prev"].as_str().unwrap()).into();
    lines[1] = serde_json::to_string(&forged).unwrap();
    write_lines(&path, &lines);
    let v = view(&path);
    let (line, reason) = broken_at(&v);
    assert_eq!(line, 3);
    assert!(reason.contains("does not follow"), "{reason}");
    assert_eq!(v.verification.verified, 2);
}

#[test]
fn reordered_and_repeated_records_break_the_chain() {
    let dir = Dir::new("reordered");
    let path = log_of(&dir, 4);
    let original = lines_of(&path);
    let mut swapped = original.clone();
    swapped.swap(1, 2);
    write_lines(&path, &swapped);
    assert_eq!(broken_at(&view(&path)).0, 2);
    let mut repeated = original.clone();
    repeated.insert(2, original[1].clone());
    write_lines(&path, &repeated);
    assert_eq!(broken_at(&view(&path)).0, 3);
}

#[test]
fn a_first_record_that_does_not_start_the_chain_breaks_it() {
    let dir = Dir::new("first");
    let path = log_of(&dir, 3);
    let mut lines = lines_of(&path);
    lines.remove(0);
    write_lines(&path, &lines);
    let v = view(&path);
    let (line, _) = broken_at(&v);
    assert_eq!((line, v.verification.verified), (1, 0));
}

#[test]
fn lines_that_are_not_records_break_the_chain_and_are_counted_not_shown() {
    let dir = Dir::new("junk");
    let path = log_of(&dir, 4);
    let original = lines_of(&path);
    let cases: Vec<(&str, String)> = vec![
        ("a blank line", String::new()),
        ("text that is not JSON", "this is not a record".to_string()),
        ("a record with a field it does not have", original[1].replacen("{", "{\"extra\":\"smuggled\",", 1)),
        ("a record with a short hash", original[1].replacen(&view(&path).records[2].record.hash, "abc", 1)),
        ("a record with a hash in capitals", original[1].replacen(&view(&path).records[2].record.hash, &view(&path).records[2].record.hash.to_uppercase(), 1)),
        ("a record that is a list", "[1,2,3]".to_string()),
    ];
    for (what, replacement) in cases {
        let mut lines = original.clone();
        lines[1] = replacement;
        write_lines(&path, &lines);
        let v = view(&path);
        assert!(!v.verification.ok, "{what}");
        let (line, reason) = broken_at(&v);
        assert_eq!(line, 2, "{what}: {reason}");
        assert_eq!(v.verification.verified, 1, "{what}");
        assert!(v.verification.unreadable_lines >= 1, "{what}");
        // the records that did parse are all shown, and none after the break claims to be verified
        assert!(v.records.iter().filter(|r| r.record.seq >= 2).all(|r| !r.verified), "{what}");
    }
    // bytes that are not text
    let mut bytes = std::fs::read(&path).unwrap();
    bytes.splice(10..12, [0xff, 0xfe]);
    std::fs::write(&path, bytes).unwrap();
    let v = view(&path);
    assert!(!v.verification.ok);
    assert_eq!(broken_at(&v).0, 1);
}

#[test]
fn a_record_that_was_not_finished_is_said_to_be_unfinished() {
    let dir = Dir::new("torn");
    let path = log_of(&dir, 3);
    // cut in the middle of the last record: the app stopped while writing it
    let bytes = std::fs::read(&path).unwrap();
    std::fs::write(&path, &bytes[..bytes.len() - 20]).unwrap();
    let v = view(&path);
    let (line, reason) = broken_at(&v);
    assert_eq!(line, 3);
    assert!(reason.contains("not complete"), "{reason}");
    assert_eq!(v.verification.verified, 2);
    // a whole last record with no line ending is no better: the next record would be glued to it
    let mut whole = std::fs::read(&path).unwrap();
    whole.clear();
    let dir2 = Dir::new("torn-whole");
    let full = log_of(&dir2, 3);
    let mut text = std::fs::read(&full).unwrap();
    text.pop();
    whole.extend(text);
    std::fs::write(&path, whole).unwrap();
    let v = view(&path);
    let (line, reason) = broken_at(&v);
    assert_eq!(line, 3);
    assert!(reason.contains("not complete"), "{reason}");
}

#[test]
fn removing_the_newest_records_is_not_detected_and_the_reader_is_told_to_say_so() {
    // a chain shows that nothing was removed from the middle, changed or reordered; the end of it has nothing after it
    // to disagree. This test records that limit so it is not mistaken for something the log does.
    let dir = Dir::new("truncated");
    let path = log_of(&dir, 5);
    let mut lines = lines_of(&path);
    lines.truncate(3);
    write_lines(&path, &lines);
    let v = view(&path);
    assert!(v.verification.ok);
    assert_eq!(v.verification.records, 3);
    assert!(!v.verification.newest_records_checked, "the view says whether the newest records could have been removed");
}

// ---- appending ------------------------------------------------------------------------------------------

#[test]
fn nothing_is_added_to_a_log_that_does_not_verify() {
    let dir = Dir::new("refuse");
    let path = log_of(&dir, 3);
    let mut lines = lines_of(&path);
    lines.remove(1);
    write_lines(&path, &lines);
    let before = std::fs::read(&path).unwrap();
    let error = append(&path, entry(9)).unwrap_err();
    assert!(error.contains("does not verify") && error.contains("nothing was added"), "{error}");
    assert_eq!(std::fs::read(&path).unwrap(), before, "the log was changed");
}

#[test]
fn a_record_with_a_missing_or_too_long_field_is_refused_and_nothing_is_cut() {
    let dir = Dir::new("fields");
    let path = log_of(&dir, 1);
    let before = std::fs::read(&path).unwrap();
    for (what, bad) in [
        ("no time", NewEntry { at: String::new(), ..entry(1) }),
        ("no who", NewEntry { who: String::new(), ..entry(1) }),
        ("no what", NewEntry { what: String::new(), ..entry(1) }),
        ("no scope", NewEntry { scope: String::new(), ..entry(1) }),
        ("a who of only spaces", NewEntry { who: "   ".into(), ..entry(1) }),
        ("a time of only spaces", NewEntry { at: " \t ".into(), ..entry(1) }),
        ("a who of 20000 characters", NewEntry { who: "w".repeat(20_000), ..entry(1) }),
        ("a detail of 20000 characters", NewEntry { detail: Some("d".repeat(20_000)), ..entry(1) }),
    ] {
        let error = append(&path, bad).unwrap_err();
        assert!(error.contains("nothing was added"), "{what}: {error}");
    }
    assert_eq!(std::fs::read(&path).unwrap(), before);
    // a long but allowed detail is kept whole
    let long = "d".repeat(16 * 1024);
    let kept = append(&path, NewEntry { detail: Some(long.clone()), ..entry(2) }).unwrap();
    assert_eq!(kept.detail.as_deref(), Some(long.as_str()));
}

#[test]
fn records_with_line_breaks_and_quotes_stay_one_line_each_and_come_back_unchanged() {
    let dir = Dir::new("escapes");
    let path = dir.log();
    let tricky = NewEntry { detail: Some("line one\nline two\r\n\t\"quoted\" \\ back é ü — 日本語 \u{1F600}".into()), ..entry(1) };
    let written = append(&path, tricky).unwrap();
    assert_eq!(lines_of(&path).len(), 1);
    let v = view(&path);
    assert!(v.verification.ok);
    assert_eq!(v.records[0].record.detail, written.detail);
}

#[test]
fn appends_from_several_threads_make_one_chain() {
    let dir = Dir::new("threads");
    let path = dir.log();
    let handles: Vec<_> = (0..8u32)
        .map(|t| {
            let path = path.clone();
            std::thread::spawn(move || {
                for n in 0..25u32 {
                    append(&path, entry(t * 100 + n)).expect("append");
                }
            })
        })
        .collect();
    for handle in handles {
        handle.join().unwrap();
    }
    let v = read_log(&path, None).unwrap();
    assert!(v.verification.ok, "{:?}", v.verification);
    assert_eq!((v.verification.records, v.total), (200, 200));
    let mut seqs: Vec<u64> = v.records.iter().map(|r| r.record.seq).collect();
    seqs.sort_unstable();
    assert_eq!(seqs, (0..200).collect::<Vec<u64>>());
}

// ---- searching and what is shown ------------------------------------------------------------------------

/// A log of `count` records written straight to the file with the real hash, so a long one is quick to make.
fn long_log(dir: &Dir, count: u64) -> PathBuf {
    let path = dir.log();
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut text = String::new();
    let mut prev = GENESIS.to_string();
    for seq in 0..count {
        let e = entry(seq as u32);
        let hash = entry_hash(seq, &e, &prev);
        let record = serde_json::json!({"seq": seq, "at": e.at, "who": e.who, "what": e.what, "scope": e.scope, "decision": e.decision, "detail": e.detail, "prev": prev, "hash": hash});
        text.push_str(&record.to_string());
        text.push('\n');
        prev = hash;
    }
    std::fs::write(&path, text).unwrap();
    path
}

#[test]
fn a_long_log_shows_the_newest_records_and_says_how_many_there_are() {
    let dir = Dir::new("long");
    let path = long_log(&dir, (MAX_ROWS as u64) + 120);
    let v = view(&path);
    assert!(v.verification.ok, "{:?}", v.verification);
    assert_eq!((v.total, v.matched, v.records.len(), v.truncated), (MAX_ROWS as u64 + 120, MAX_ROWS as u64 + 120, MAX_ROWS, true));
    assert_eq!(v.records[0].record.seq, MAX_ROWS as u64 + 119, "newest first");
    assert_eq!(v.records[MAX_ROWS - 1].record.seq, 120);
}

#[test]
fn a_search_finds_text_in_any_field_without_regard_to_case_and_the_whole_chain_is_still_checked() {
    let dir = Dir::new("search");
    let path = log_of(&dir, 12);
    let found = read_log(&path, Some("DETAIL NUMBER 7")).unwrap();
    assert_eq!((found.matched, found.total, found.records.len()), (1, 12, 1));
    assert_eq!(found.records[0].record.seq, 7);
    // each field is searched
    for (query, expect_some) in [("agent:main", true), ("policy.change", true), ("project:demo-5", true), ("deny", true), ("2026-11-19T12:03", true), ("not anywhere in it", false)] {
        let v = read_log(&path, Some(query)).unwrap();
        assert_eq!(v.matched > 0, expect_some, "{query}");
    }
    // characters that mean something to a pattern mean nothing here
    assert_eq!(read_log(&path, Some(".*")).unwrap().matched, 0);
    assert_eq!(read_log(&path, Some("detail number (7|8)")).unwrap().matched, 0);
    // an empty or blank query is no query
    assert_eq!(read_log(&path, Some("   ")).unwrap().matched, 12);
    assert_eq!(read_log(&path, Some("")).unwrap().matched, 12);
    // a search that matches nothing still says whether the chain is whole
    let mut lines = lines_of(&path);
    lines.remove(5);
    write_lines(&path, &lines);
    let none = read_log(&path, Some("not anywhere in it")).unwrap();
    assert_eq!(none.matched, 0);
    assert!(!none.verification.ok);
    assert_eq!(none.verification.records, 11);
}

#[test]
fn a_query_that_is_too_long_is_refused() {
    let dir = Dir::new("query");
    let path = log_of(&dir, 1);
    let error = read_log(&path, Some(&"q".repeat(MAX_QUERY_CHARS + 1))).unwrap_err();
    assert!(error.contains("too long"), "{error}");
    assert!(read_log(&path, Some(&"q".repeat(MAX_QUERY_CHARS))).is_ok());
}

#[test]
fn a_log_that_cannot_be_read_whole_is_an_error_and_never_a_verified_prefix() {
    let dir = Dir::new("big");
    let path = dir.log();
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let file = std::fs::File::create(&path).unwrap();
    file.set_len(MAX_LOG_BYTES + 1).unwrap();
    drop(file);
    let error = read_log(&path, None).unwrap_err();
    assert!(error.contains("too large") && error.contains("not shown as verified"), "{error}");
    // and nothing is appended to it
    assert!(append(&path, entry(1)).unwrap_err().contains("too large"));
    // a directory where the log should be is an error that says so
    let other = Dir::new("dir-in-place");
    std::fs::create_dir_all(other.log()).unwrap();
    let error = read_log(&other.log(), None).unwrap_err();
    assert!(error.contains("not a file"), "{error}");
    // what the page puts after "Could not read the audit log:" does not say it again
    assert!(!error.to_lowercase().contains("audit log"), "{error}");
}

#[test]
fn the_view_is_sent_to_the_webview_with_these_names() {
    let dir = Dir::new("shape");
    let path = log_of(&dir, 2);
    let json = serde_json::to_value(view(&path)).unwrap();
    let mut keys: Vec<&str> = json.as_object().unwrap().keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(keys, ["full", "matched", "records", "total", "truncated", "verification"]);
    let record = &json["records"][0];
    let mut record_keys: Vec<&str> = record.as_object().unwrap().keys().map(String::as_str).collect();
    record_keys.sort_unstable();
    assert_eq!(record_keys, ["at", "decision", "detail", "hash", "prev", "scope", "seq", "verified", "what", "who"]);
    let v = &json["verification"];
    let mut v_keys: Vec<&str> = v.as_object().unwrap().keys().map(String::as_str).collect();
    v_keys.sort_unstable();
    assert_eq!(v_keys, ["broken", "newestRecordsChecked", "ok", "records", "unreadableLines", "verified"]);
    assert!(v["broken"].is_null());
    assert_eq!(v["newestRecordsChecked"], false);
}

#[test]
fn check_is_the_same_whether_the_bytes_come_from_a_file_or_not() {
    let dir = Dir::new("check");
    let path = log_of(&dir, 3);
    let (records, verification) = check(&std::fs::read(&path).unwrap());
    assert_eq!(records.len(), 3);
    assert!(verification.ok);
    let (none, empty) = check(b"");
    assert!(none.is_empty() && empty.ok);
}

// ---- what the first review found --------------------------------------------------------------------

#[test]
fn a_read_stops_one_byte_past_the_limit_whatever_the_source_says_about_its_length() {
    // a file can grow after its size was read, and some files report a length that is not their content
    let exactly = read_limited(std::io::repeat(b'x').take(100), 100).expect("exactly the limit is allowed");
    assert_eq!(exactly.len(), 100);
    let error = read_limited(std::io::repeat(b'x').take(101), 100).unwrap_err();
    assert!(error.contains("too large") && error.contains("not shown as verified"), "{error}");
    // a source that never ends is stopped, not read for ever
    let endless = read_limited(std::io::repeat(b'x'), 1000).unwrap_err();
    assert!(endless.contains("too large"), "{endless}");
    assert!(read_limited(std::io::empty(), 100).unwrap().is_empty());
}

use std::io::Read as _;

#[test]
fn a_seq_a_page_could_not_show_exactly_is_not_a_record() {
    let dir = Dir::new("big-seq");
    let path = log_of(&dir, 2);
    let mut lines = lines_of(&path);
    let mut forged: serde_json::Value = serde_json::from_str(&lines[1]).unwrap();
    // 2^53 is the first integer a JavaScript number cannot keep exactly
    forged["seq"] = serde_json::json!(MAX_SEQ + 1);
    lines[1] = serde_json::to_string(&forged).unwrap();
    write_lines(&path, &lines);
    let v = view(&path);
    assert!(!v.verification.ok);
    let (line, reason) = broken_at(&v);
    assert_eq!(line, 2);
    assert!(reason.contains("not a valid record"), "{reason}");
    assert_eq!((v.verification.records, v.verification.unreadable_lines), (1, 1));
    // and the largest one that can be shown is still read as a record (it breaks the chain as a seq that is not next)
    forged["seq"] = serde_json::json!(MAX_SEQ);
    lines[1] = serde_json::to_string(&forged).unwrap();
    write_lines(&path, &lines);
    let v = view(&path);
    assert!(broken_at(&v).1.contains("missing or reordered"), "{:?}", v.verification);
    assert_eq!(v.verification.unreadable_lines, 0);
}

#[test]
fn exactly_the_row_limit_of_matches_is_not_a_cut_list_and_one_more_is() {
    let dir = Dir::new("boundary");
    let at_limit = view(&long_log(&dir, MAX_ROWS as u64));
    assert_eq!((at_limit.records.len(), at_limit.matched, at_limit.truncated), (MAX_ROWS, MAX_ROWS as u64, false));
    let over = Dir::new("boundary-over");
    let one_more = view(&long_log(&over, MAX_ROWS as u64 + 1));
    assert_eq!((one_more.records.len(), one_more.matched, one_more.truncated), (MAX_ROWS, MAX_ROWS as u64 + 1, true));
}

#[cfg(windows)]
#[test]
fn a_log_another_program_holds_locked_cannot_be_read_and_is_not_taken_for_an_empty_one() {
    use std::os::windows::fs::OpenOptionsExt;
    let dir = Dir::new("locked");
    let path = log_of(&dir, 3);
    // share mode 0: nobody else may open the file while this handle is open
    let holder = std::fs::OpenOptions::new().read(true).share_mode(0).open(&path).unwrap();
    let error = read_log(&path, None).unwrap_err();
    assert!(!error.is_empty());
    let appended = append(&path, entry(9)).unwrap_err();
    assert!(appended.contains("nothing was added"), "{appended}");
    drop(holder);
    // and once it is let go, the log is whole and nothing was added
    assert_eq!(read_log(&path, None).unwrap().verification.records, 3);
}

#[test]
fn only_not_found_is_an_empty_log_and_any_other_failure_to_ask_about_the_file_is_an_error() {
    // what a real file cannot be made to say on every platform: a folder the user may not search, a failing disk
    let path = Path::new("a-log-that-is-not-asked-about.jsonl");
    for kind in [std::io::ErrorKind::PermissionDenied, std::io::ErrorKind::TimedOut, std::io::ErrorKind::Other, std::io::ErrorKind::InvalidInput] {
        let error = read_bytes_given(path, Err(std::io::Error::from(kind))).unwrap_err();
        assert!(!error.is_empty(), "{kind:?}");
    }
    assert_eq!(read_bytes_given(path, Err(std::io::Error::from(std::io::ErrorKind::NotFound))), Ok(Vec::new()));
}
