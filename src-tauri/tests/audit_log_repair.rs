// Tests of the audit log's repair and of splitting a long detail into numbered records (work order 8aba9518; ADR 0007,
// 0015 and 0019). The log is the approval gate's record of every decision, and the gate refuses what it cannot record, so a
// log that stays broken would stop every agent. These tests hold that the owner can repair it, and that a repair never
// makes a break disappear: what was set aside is kept, byte for byte, and the repair is itself a record in the chain.
use std::path::{Path, PathBuf};

use dream_command_lib::commands::audit_log::{
    append, append_many, append_split, log_path, read_log, repair, replace_log_with, rfc3339_utc, NewEntry, RepairKind, FULL_HEADROOM_BYTES, GENESIS, MAX_DETAIL_PARTS, MAX_FIELD_CHARS, MAX_LOG_BYTES,
};
use sha2::{Digest, Sha256};

struct Dir(PathBuf);

impl Dir {
    fn new(tag: &str) -> Dir {
        let dir = std::env::temp_dir().join(format!("audit-repair-{}-{tag}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Dir(dir)
    }

    fn log(&self) -> PathBuf {
        log_path(&self.0)
    }

    fn folder(&self) -> PathBuf {
        self.0.join("audit")
    }

    fn files(&self) -> Vec<String> {
        let mut names: Vec<String> = match std::fs::read_dir(self.folder()) {
            Ok(entries) => entries.map(|e| e.unwrap().file_name().to_string_lossy().to_string()).collect(),
            Err(_) => Vec::new(),
        };
        names.sort();
        names
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn entry(n: u32) -> NewEntry {
    NewEntry {
        at: format!("2026-12-04T12:{:02}:00Z", n % 60),
        who: "agent:main".into(),
        what: "approval.decision".into(),
        scope: format!("session:s{n}"),
        decision: Some("deny".into()),
        detail: Some(format!("tool number {n}")),
    }
}

fn log_of(dir: &Dir, count: u32) -> PathBuf {
    let path = dir.log();
    for n in 0..count {
        append(&path, entry(n)).expect("append");
    }
    path
}

fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

const NOW: &str = "2026-12-04T13:00:00Z";

// ---- a long detail is split, never cut and never refused for its length alone -----------------------------------

#[test]
fn a_detail_within_the_limit_is_one_record_with_its_what_unchanged() {
    let dir = Dir::new("split-one");
    let path = dir.log();
    let long = "d".repeat(MAX_FIELD_CHARS);
    let written = append_split(&path, NewEntry { detail: Some(long.clone()), ..entry(1) }).unwrap();
    assert_eq!(written.len(), 1);
    assert_eq!(written[0].what, "approval.decision");
    assert_eq!(written[0].detail.as_deref(), Some(long.as_str()));
    // the limit is in characters: this is twice the limit in bytes and is still one record
    let wide = "é".repeat(MAX_FIELD_CHARS);
    assert!(wide.len() > MAX_FIELD_CHARS);
    let written = append_split(&path, NewEntry { detail: Some(wide.clone()), ..entry(2) }).unwrap();
    assert_eq!(written.len(), 1);
    assert_eq!(written[0].what, "approval.decision", "one record keeps its name and is not numbered");
    assert_eq!(written[0].detail.as_deref(), Some(wide.as_str()));
}

#[test]
fn a_longer_detail_becomes_numbered_records_of_one_decision_that_join_back_to_the_whole() {
    let dir = Dir::new("split-many");
    let path = dir.log();
    // multi-byte characters, so that a cut by bytes would land inside one
    let long: String = "é—ü".chars().cycle().take(MAX_FIELD_CHARS * 2 + 5).collect();
    let before = append(&path, entry(0)).unwrap();
    let written = append_split(&path, NewEntry { detail: Some(long.clone()), ..entry(1) }).unwrap();
    assert_eq!(written.len(), 3);
    for (index, record) in written.iter().enumerate() {
        assert_eq!(record.what, format!("approval.decision (part {} of 3)", index + 1));
        assert_eq!(record.who, "agent:main");
        assert_eq!(record.scope, "session:s1");
        assert_eq!(record.at, "2026-12-04T12:01:00Z");
        assert!(record.detail.as_deref().unwrap().chars().count() <= MAX_FIELD_CHARS);
        assert_eq!(record.seq, 1 + index as u64);
    }
    // the decision is stated once, on the first part, so that one decision is counted once
    assert_eq!(written[0].decision.as_deref(), Some("deny"));
    assert_eq!(written[1].decision, None);
    assert_eq!(written[2].decision, None);
    let joined: String = written.iter().map(|r| r.detail.clone().unwrap()).collect();
    assert_eq!(joined, long);
    // and the log, with the record before them, is one chain that verifies
    let view = read_log(&path, None).unwrap();
    assert!(view.verification.ok, "{:?}", view.verification);
    assert_eq!(view.total, 4);
    assert_eq!(written[0].prev, before.hash);
}

#[test]
fn a_detail_over_the_most_parts_is_refused_whole_and_the_log_is_unchanged() {
    let dir = Dir::new("split-cap");
    let path = log_of(&dir, 2);
    let before = std::fs::read(&path).unwrap();
    let at_the_cap = "x".repeat(MAX_FIELD_CHARS * MAX_DETAIL_PARTS);
    let written = append_split(&path, NewEntry { detail: Some(at_the_cap), ..entry(5) }).unwrap();
    assert_eq!(written.len(), MAX_DETAIL_PARTS);
    let after_cap = std::fs::read(&path).unwrap();
    assert!(after_cap.len() > before.len());

    let over = "x".repeat(MAX_FIELD_CHARS * MAX_DETAIL_PARTS + 1);
    let error = append_split(&path, NewEntry { detail: Some(over), ..entry(6) }).unwrap_err();
    assert!(error.contains("nothing was added"), "{error}");
    assert_eq!(std::fs::read(&path).unwrap(), after_cap, "a refusal leaves the log as it was");
}

#[test]
fn the_other_fields_are_still_held_to_their_limit_and_a_refusal_adds_nothing() {
    let dir = Dir::new("split-fields");
    let path = log_of(&dir, 1);
    let before = std::fs::read(&path).unwrap();
    for bad in [
        NewEntry { who: "w".repeat(MAX_FIELD_CHARS + 1), ..entry(2) },
        NewEntry { what: "w".repeat(MAX_FIELD_CHARS), detail: Some("d".repeat(MAX_FIELD_CHARS + 1)), ..entry(2) },
        NewEntry { scope: String::new(), detail: Some("d".repeat(MAX_FIELD_CHARS + 1)), ..entry(2) },
    ] {
        let error = append_split(&path, bad).unwrap_err();
        assert!(error.contains("nothing was added"), "{error}");
    }
    assert_eq!(std::fs::read(&path).unwrap(), before);
}

#[test]
fn all_the_parts_of_a_split_are_written_in_one_write_so_a_stop_cannot_leave_some_of_them_whole() {
    // what a stop in the middle of the write leaves is an unfinished last line, which the next test repairs; the parts are
    // one write of one buffer, and the file's bytes after a split are exactly the parts' lines and nothing else
    let dir = Dir::new("split-bytes");
    let path = dir.log();
    let written = append_split(&path, NewEntry { detail: Some("é".repeat(MAX_FIELD_CHARS + 1)), ..entry(1) }).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert_eq!(text.lines().count(), written.len());
    assert!(text.ends_with('\n'));
}

// ---- repair of an unfinished last line ---------------------------------------------------------------------------

/// Leaves the log with `count` records and then the first `cut` bytes of one more line, with no line ending.
fn with_unfinished_line(dir: &Dir, count: u32, cut: usize) -> (PathBuf, Vec<u8>, Vec<u8>) {
    let path = log_of(dir, count);
    let whole = std::fs::read(&path).unwrap();
    append(&path, entry(99)).unwrap();
    let all = std::fs::read(&path).unwrap();
    let extra = all[whole.len()..all.len() - 1].to_vec();
    let partial = extra[..cut].to_vec();
    let mut bytes = whole.clone();
    bytes.extend_from_slice(&partial);
    std::fs::write(&path, bytes).unwrap();
    (path, whole, partial)
}

#[test]
fn an_unfinished_last_line_is_set_aside_whole_and_the_chain_goes_on_with_a_record_that_says_so() {
    let dir = Dir::new("unfinished");
    let (path, whole, partial) = with_unfinished_line(&dir, 3, 40);
    let view = read_log(&path, None).unwrap();
    assert!(!view.verification.ok);
    assert!(view.verification.broken.as_ref().unwrap().reason.contains("not complete"));

    let done = repair(&path, NOW).unwrap();
    assert_eq!(done.kind, RepairKind::UnfinishedLine);
    assert_eq!(done.kept_bytes, partial.len() as u64);
    assert_eq!(done.kept_sha256, sha256(&partial));

    // the set-aside bytes are kept, exactly, in a file beside the log, and are not the log
    let kept = dir.folder().join(&done.kept_file);
    assert_eq!(std::fs::read(&kept).unwrap(), partial);
    assert_ne!(kept, path);

    // the log verifies again, the records before are the very bytes they were, and one record follows that says what happened
    let after = std::fs::read(&path).unwrap();
    assert!(after.starts_with(&whole), "the verified records are untouched");
    let view = read_log(&path, None).unwrap();
    assert!(view.verification.ok, "{:?}", view.verification);
    assert_eq!(view.total, 4);
    let newest = &view.records[0].record;
    assert_eq!(newest, &done.record);
    assert_eq!(newest.who, "owner");
    assert_eq!(newest.what, "audit log repaired");
    assert_eq!(newest.at, NOW);
    let detail = newest.detail.as_deref().unwrap();
    assert!(detail.contains(&done.kept_file) && detail.contains(&sha256(&partial)) && detail.contains("unfinished"), "{detail}");
    assert!(detail.contains(&format!("{} bytes", partial.len())), "{detail}");

    // and the log can be added to again
    append(&path, entry(100)).unwrap();
    assert!(read_log(&path, None).unwrap().verification.ok);
}

#[test]
fn a_log_that_is_only_an_unfinished_line_is_repaired_into_a_log_that_starts_with_the_repair() {
    let dir = Dir::new("unfinished-only");
    std::fs::create_dir_all(dir.folder()).unwrap();
    std::fs::write(dir.log(), b"{\"seq\":0,\"at\":\"2026").unwrap();
    let done = repair(&dir.log(), NOW).unwrap();
    assert_eq!(done.kind, RepairKind::UnfinishedLine);
    assert_eq!(done.record.seq, 0);
    assert_eq!(done.record.prev, GENESIS);
    assert_eq!(std::fs::read(dir.folder().join(&done.kept_file)).unwrap(), b"{\"seq\":0,\"at\":\"2026");
    assert!(read_log(&dir.log(), None).unwrap().verification.ok);
}

#[test]
fn a_last_line_that_is_whole_but_for_its_line_ending_is_also_set_aside_and_not_adopted() {
    let dir = Dir::new("unfinished-whole");
    let (path, _, partial) = with_unfinished_line(&dir, 2, 0);
    // put the whole line back without its line ending
    let all_but_ending = {
        let mut copy = std::fs::read(&path).unwrap();
        let line = {
            let scratch = Dir::new("unfinished-whole-scratch");
            let other = log_of(&scratch, 2);
            append(&other, entry(99)).unwrap();
            let bytes = std::fs::read(&other).unwrap();
            let own = std::fs::read(&path).unwrap();
            bytes[own.len()..bytes.len() - 1].to_vec()
        };
        copy.extend_from_slice(&line);
        copy
    };
    assert!(partial.is_empty());
    std::fs::write(&path, &all_but_ending).unwrap();
    assert!(!read_log(&path, None).unwrap().verification.ok);
    let done = repair(&path, NOW).unwrap();
    assert_eq!(done.kind, RepairKind::UnfinishedLine);
    assert!(done.kept_bytes > 100);
    let view = read_log(&path, None).unwrap();
    assert!(view.verification.ok);
    assert_eq!(view.total, 3, "the whole-looking line was kept aside, not made a record");
}

// ---- repair of a broken chain ------------------------------------------------------------------------------------

fn change_second_record(path: &Path) -> Vec<u8> {
    let text = std::fs::read_to_string(path).unwrap();
    let changed = text.replacen("deny", "allow", 2);
    assert_ne!(text, changed);
    std::fs::write(path, changed.as_bytes()).unwrap();
    changed.into_bytes()
}

#[test]
fn a_broken_chain_is_kept_whole_as_evidence_and_a_new_log_starts_that_names_it() {
    let dir = Dir::new("broken");
    let path = log_of(&dir, 4);
    let broken_bytes = change_second_record(&path);
    let before = read_log(&path, None).unwrap();
    assert!(!before.verification.ok);
    let first_failure = before.verification.broken.clone().unwrap();

    let done = repair(&path, NOW).unwrap();
    assert_eq!(done.kind, RepairKind::BrokenChain);
    assert_eq!(done.kept_bytes, broken_bytes.len() as u64);
    assert_eq!(done.kept_sha256, sha256(&broken_bytes));

    // the old log is kept exactly, beside the new one, under a name that says it is broken, and is still readable
    let kept = dir.folder().join(&done.kept_file);
    assert!(done.kept_file.contains("broken"), "{}", done.kept_file);
    assert_eq!(std::fs::read(&kept).unwrap(), broken_bytes);
    let still = read_log(&kept, None).unwrap();
    assert!(!still.verification.ok, "the kept log still shows its break");
    assert_eq!(still.verification.broken.as_ref().unwrap().line, first_failure.line);

    // the new log verifies and has one record, the first of a new chain, saying what it replaced and where it failed
    let view = read_log(&path, None).unwrap();
    assert!(view.verification.ok);
    assert_eq!(view.total, 1);
    let first = &view.records[0].record;
    assert_eq!(first, &done.record);
    assert_eq!((first.seq, first.prev.as_str()), (0, GENESIS));
    assert_eq!((first.who.as_str(), first.what.as_str()), ("owner", "audit log repaired"));
    let detail = first.detail.as_deref().unwrap();
    for part in [done.kept_file.as_str(), &sha256(&broken_bytes), &format!("line {}", first_failure.line), &first_failure.reason, &format!("{} bytes", broken_bytes.len())] {
        assert!(detail.contains(part), "{part} is missing from: {detail}");
    }
    append(&path, entry(7)).unwrap();
    assert!(read_log(&path, None).unwrap().verification.ok);
}

#[test]
fn a_line_that_is_not_a_record_and_a_log_with_a_gap_are_broken_chains_too() {
    let dir = Dir::new("broken-other");
    let path = log_of(&dir, 3);
    let mut text = std::fs::read_to_string(&path).unwrap();
    text.push_str("this is not a record\n");
    std::fs::write(&path, &text).unwrap();
    assert_eq!(repair(&path, NOW).unwrap().kind, RepairKind::BrokenChain);

    let dir = Dir::new("broken-gap");
    let path = log_of(&dir, 4);
    let lines: Vec<String> = std::fs::read_to_string(&path).unwrap().lines().map(str::to_string).collect();
    std::fs::write(&path, format!("{}\n{}\n{}\n", lines[0], lines[2], lines[3])).unwrap();
    assert_eq!(repair(&path, NOW).unwrap().kind, RepairKind::BrokenChain);
}

#[test]
fn an_unfinished_line_after_a_break_is_a_broken_chain_and_the_whole_file_is_kept() {
    let dir = Dir::new("both");
    let (path, _, _) = with_unfinished_line(&dir, 3, 30);
    change_second_record(&path);
    let bytes = std::fs::read(&path).unwrap();
    let done = repair(&path, NOW).unwrap();
    assert_eq!(done.kind, RepairKind::BrokenChain);
    assert_eq!(std::fs::read(dir.folder().join(&done.kept_file)).unwrap(), bytes);
}

// ---- what a repair will not do ------------------------------------------------------------------------------------

#[test]
fn a_log_that_verifies_is_not_repaired_and_nothing_changes() {
    let dir = Dir::new("fine");
    let path = log_of(&dir, 3);
    let before = std::fs::read(&path).unwrap();
    let files = dir.files();
    let error = repair(&path, NOW).unwrap_err();
    assert!(error.contains("nothing to repair"), "{error}");
    assert_eq!(std::fs::read(&path).unwrap(), before);
    assert_eq!(dir.files(), files);
}

#[test]
fn a_log_that_does_not_exist_has_nothing_to_repair() {
    let dir = Dir::new("missing");
    let error = repair(&dir.log(), NOW).unwrap_err();
    assert!(error.contains("nothing to repair"), "{error}");
    assert!(dir.files().is_empty());
}

#[test]
fn a_repair_with_no_time_is_refused() {
    let dir = Dir::new("no-time");
    let (path, _, _) = with_unfinished_line(&dir, 2, 20);
    let before = std::fs::read(&path).unwrap();
    assert!(repair(&path, "  ").unwrap_err().contains("nothing was changed"));
    assert_eq!(std::fs::read(&path).unwrap(), before);
}

#[test]
fn when_the_place_for_what_is_set_aside_cannot_be_written_the_log_is_left_exactly_as_it_was() {
    // an unfinished line: a folder stands where the file of the set-aside bytes would go
    let dir = Dir::new("blocked-unfinished");
    let (path, _, partial) = with_unfinished_line(&dir, 2, 25);
    let before = std::fs::read(&path).unwrap();
    std::fs::create_dir_all(dir.folder().join(format!("audit.unfinished-{}.part", &sha256(&partial)[..16]))).unwrap();
    let error = repair(&path, NOW).unwrap_err();
    assert!(error.contains("nothing was changed"), "{error}");
    assert_eq!(std::fs::read(&path).unwrap(), before);

    // a broken chain: the same
    let dir = Dir::new("blocked-broken");
    let path = log_of(&dir, 3);
    let broken = change_second_record(&path);
    std::fs::create_dir_all(dir.folder().join(format!("audit.broken-{}.jsonl", &sha256(&broken)[..16]))).unwrap();
    let error = repair(&path, NOW).unwrap_err();
    assert!(error.contains("nothing was changed"), "{error}");
    assert_eq!(std::fs::read(&path).unwrap(), broken);
}

#[test]
fn a_file_of_the_same_name_with_other_content_is_never_overwritten() {
    let dir = Dir::new("collision");
    let path = log_of(&dir, 3);
    let broken = change_second_record(&path);
    let name = format!("audit.broken-{}.jsonl", &sha256(&broken)[..16]);
    std::fs::write(dir.folder().join(&name), b"something else that was kept").unwrap();
    let error = repair(&path, NOW).unwrap_err();
    assert!(error.contains("nothing was changed"), "{error}");
    assert_eq!(std::fs::read(dir.folder().join(&name)).unwrap(), b"something else that was kept");
    assert_eq!(std::fs::read(&path).unwrap(), broken);
}

#[test]
fn a_file_of_the_same_name_and_length_with_other_content_is_never_taken_for_the_evidence() {
    let dir = Dir::new("collision-same-length");
    let path = log_of(&dir, 3);
    let broken = change_second_record(&path);
    let name = format!("audit.broken-{}.jsonl", &sha256(&broken)[..16]);
    let mut other = broken.clone();
    other[0] ^= 1;
    std::fs::write(dir.folder().join(&name), &other).unwrap();
    let error = repair(&path, NOW).unwrap_err();
    assert!(error.contains("other content") && error.contains("nothing was changed"), "{error}");
    assert_eq!(std::fs::read(dir.folder().join(&name)).unwrap(), other);
    assert_eq!(std::fs::read(&path).unwrap(), broken);
    // the same bytes already kept, by an earlier repair that was stopped before the log was replaced, are the same evidence: the repair goes on
    std::fs::write(dir.folder().join(&name), &broken).unwrap();
    let done = repair(&path, NOW).unwrap();
    assert_eq!(done.kept_file, name);
    assert_eq!(std::fs::read(dir.folder().join(&name)).unwrap(), broken);
    assert!(read_log(&path, None).unwrap().verification.ok);
}

#[test]
fn what_is_kept_is_written_beside_and_renamed_in_so_a_half_made_file_of_an_earlier_try_does_not_stop_a_repair() {
    let dir = Dir::new("half-made");
    let path = log_of(&dir, 3);
    let broken = change_second_record(&path);
    let name = format!("audit.broken-{}.jsonl", &sha256(&broken)[..16]);
    // a stop in the middle of writing it left this behind: it is not under the name a repair looks for
    std::fs::write(dir.folder().join(format!("{name}.keeping")), b"a short half").unwrap();
    let done = repair(&path, NOW).unwrap();
    assert_eq!(done.kept_file, name);
    assert_eq!(std::fs::read(dir.folder().join(&name)).unwrap(), broken);
    assert!(!dir.folder().join(format!("{name}.keeping")).exists(), "no half-made file is left");
    assert!(read_log(&path, None).unwrap().verification.ok);
}

#[test]
fn a_replacement_whose_last_step_fails_is_an_error_leaves_the_old_log_and_removes_the_new_file_beside_it() {
    let dir = Dir::new("rename-fails");
    let path = log_of(&dir, 3);
    let before = std::fs::read(&path).unwrap();
    let files = dir.files();
    let error = replace_log_with(&path, b"the new log", |_, _| Err(std::io::Error::other("the log is in use"))).unwrap_err();
    assert!(error.contains("could not be replaced") && error.contains("in use") && error.contains("nothing was changed"), "{error}");
    assert_eq!(std::fs::read(&path).unwrap(), before);
    assert_eq!(dir.files(), files, "the half-made file is gone");
    // and when it works, the new bytes are the log
    replace_log_with(&path, b"the new log", |from, to| std::fs::rename(from, to)).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"the new log");
    assert_eq!(dir.files(), files);
}

#[test]
fn a_second_repair_keeps_the_first_one_s_evidence_and_adds_its_own() {
    let dir = Dir::new("twice");
    let path = log_of(&dir, 3);
    let first_bytes = change_second_record(&path);
    let first = repair(&path, NOW).unwrap();
    append(&path, entry(8)).unwrap();
    append(&path, entry(9)).unwrap();
    change_second_record(&path);
    let second = repair(&path, "2026-12-04T14:00:00Z").unwrap();
    assert_ne!(first.kept_file, second.kept_file);
    assert_eq!(std::fs::read(dir.folder().join(&first.kept_file)).unwrap(), first_bytes);
    assert!(dir.folder().join(&second.kept_file).is_file());
    assert!(read_log(&path, None).unwrap().verification.ok);
}

// ---- the owner's command, and only the owner's -----------------------------------------------------------------

#[test]
fn the_command_the_webview_calls_takes_no_path_and_is_registered() {
    // a tripwire on the source, not a proof: the webview can say only "repair", and where the log is, is not its to say
    let source = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/commands/audit_log.rs")).unwrap();
    let signature = source
        .split("pub async fn audit_log_repair(")
        .nth(1)
        .expect("the command exists")
        .split(')')
        .next()
        .unwrap()
        .replace(char::is_whitespace, "");
    assert_eq!(signature, "app:tauri::AppHandle", "{signature}");
    let lib = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/lib.rs")).unwrap();
    assert!(lib.contains("audit_log_repair"), "the command is registered");
    // an agent's tools never include it: the repair is not offered through the supervisor's backend traits
    let backend = std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("src/supervisor/backend.rs")).unwrap();
    assert!(!backend.contains("repair"), "no backend can reach the repair");
}

#[test]
fn the_time_of_a_repair_is_rfc_3339_in_utc() {
    // the expected values were made by Python's calendar.timegm, not by this crate
    assert_eq!(rfc3339_utc(0), "1970-01-01T00:00:00Z");
    assert_eq!(rfc3339_utc(1_796_389_200), "2026-12-04T13:00:00Z");
    assert_eq!(rfc3339_utc(1_709_251_199), "2024-02-29T23:59:59Z");
}

// ---- a log that is full ------------------------------------------------------------------------------------------

/// `count` records of a detail of `chars` characters, as one write.
fn many(count: usize, chars: usize) -> Vec<NewEntry> {
    (0..count).map(|n| NewEntry { detail: Some("d".repeat(chars)), ..entry(n as u32) }).collect()
}

#[test]
fn a_log_is_never_made_larger_than_it_can_be_read_it_says_when_it_is_nearly_full_and_a_repair_starts_a_new_one_keeping_the_old() {
    let dir = Dir::new("full");
    let path = dir.log();
    let limit = MAX_LOG_BYTES as usize;
    // about 62 MiB of records of 16,000 characters: room left, so not full
    let each = 16_000 + 330;
    append_many(&path, many((limit - 2 * FULL_HEADROOM_BYTES as usize) / each, 16_000)).unwrap();
    let view = read_log(&path, None).unwrap();
    assert!(view.verification.ok, "{:?}", view.verification);
    assert!(!view.full, "there is room for a good deal more");
    assert!(repair(&path, NOW).unwrap_err().contains("nothing to repair"), "a log with room is not repaired");

    // a little under a megabyte of room: full, and still added to
    let size = std::fs::metadata(&path).unwrap().len() as usize;
    let more = (limit - FULL_HEADROOM_BYTES as usize + 4096 - size) / each + 1;
    append_many(&path, many(more, 16_000)).unwrap();
    let view = read_log(&path, None).unwrap();
    assert!(view.verification.ok && view.full, "{:?} full={}", view.verification, view.full);
    assert!(std::fs::metadata(&path).unwrap().len() <= MAX_LOG_BYTES);

    // a write that would pass the limit is refused whole, and the log is as it was
    let before = std::fs::read(&path).unwrap();
    let room = limit - before.len();
    let error = append_many(&path, many(room / each + 2, 16_000)).unwrap_err();
    assert!(error.contains("audit log is full") && error.contains("nothing was added"), "{error}");
    assert_eq!(std::fs::read(&path).unwrap(), before);
    // so it can always be read, and a small record that fits is still taken
    assert!(read_log(&path, None).unwrap().verification.ok);

    // the owner starts a new log: the old one is kept whole, byte for byte, and the new chain says so
    let done = repair(&path, NOW).unwrap();
    assert_eq!(done.kind, RepairKind::FullLog);
    assert!(done.kept_file.starts_with("audit.full-") && done.kept_file.ends_with(".jsonl"), "{}", done.kept_file);
    assert_eq!(done.kept_bytes, before.len() as u64);
    assert_eq!(done.kept_sha256, sha256(&before));
    assert_eq!(std::fs::read(dir.folder().join(&done.kept_file)).unwrap(), before);
    let view = read_log(&path, None).unwrap();
    assert!(view.verification.ok && !view.full);
    assert_eq!(view.total, 1);
    let detail = done.record.detail.as_deref().unwrap();
    assert!(detail.contains("verified and was full") && detail.contains(&done.kept_file) && detail.contains(&sha256(&before)), "{detail}");
    // the kept log is still a log that verifies and reads on its own
    assert!(read_log(&dir.folder().join(&done.kept_file), None).unwrap().verification.ok);
    append(&path, entry(1)).unwrap();
}

#[test]
fn a_repair_never_makes_the_log_larger_than_it_can_be_read_and_one_with_no_room_for_its_record_keeps_the_whole_log_instead() {
    let dir = Dir::new("full-torn");
    let path = dir.log();
    let limit = MAX_LOG_BYTES as usize;
    let each = 16_000 + 330;
    append_many(&path, many((limit - 40_000) / each, 16_000)).unwrap();
    // fill what is left, a record at a time, until fewer than 150 bytes of room are left (a record that does not fit is refused, and a
    // smaller one is tried)
    let mut margin = 420;
    let mut tries = 0;
    loop {
        let room = limit - std::fs::metadata(&path).unwrap().len() as usize;
        if room < 150 {
            break;
        }
        tries += 1;
        assert!(tries < 600, "the log could not be filled: {room} bytes of room");
        let wanted = room.saturating_sub(margin).clamp(1, 16_000);
        if append_many(&path, many(1, wanted)).is_err() {
            margin += 40;
        }
    }
    let size = std::fs::metadata(&path).unwrap().len() as usize;
    assert!(size <= limit && limit - size < 150, "{size}");
    // a stop in the middle of one more write: 40 bytes of a line with no ending
    let mut bytes = std::fs::read(&path).unwrap();
    bytes.extend_from_slice(b"{\"seq\":99999,\"at\":\"2026-12-04T1\",\"who\":\"");
    std::fs::write(&path, &bytes).unwrap();
    assert!(!read_log(&path, None).unwrap().verification.ok, "the unfinished line is a break");
    assert!(bytes.len() <= limit, "the log with the torn line can still be read");

    let done = repair(&path, NOW).unwrap();
    // the repair's record (about 500 bytes) does not fit after these records, so nothing was set aside in place: the whole log is kept and a new one started
    assert_eq!(done.kind, RepairKind::BrokenChain);
    assert_eq!(std::fs::read(dir.folder().join(&done.kept_file)).unwrap(), bytes);
    let after = std::fs::metadata(&path).unwrap().len();
    assert!(after <= MAX_LOG_BYTES && after < 4096, "{after}");
    let view = read_log(&path, None).unwrap();
    assert!(view.verification.ok && !view.full, "{:?}", view.verification);
    append(&path, entry(1)).unwrap();
}

/// A file of the kept name and the same length as the log, which cannot be read, so that it cannot be compared with the log.
#[cfg(any(windows, unix))]
#[test]
fn a_file_of_the_kept_name_that_cannot_be_read_to_compare_stops_the_repair_and_changes_nothing() {
    let dir = Dir::new("kept-unreadable");
    let path = log_of(&dir, 3);
    let broken = change_second_record(&path);
    let name = format!("audit.broken-{}.jsonl", &sha256(&broken)[..16]);
    let kept = dir.folder().join(&name);
    std::fs::write(&kept, &broken).unwrap();
    #[cfg(windows)]
    let _held = {
        use std::os::windows::fs::OpenOptionsExt;
        std::fs::OpenOptions::new().read(true).share_mode(0).open(&kept).unwrap()
    };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&kept, std::fs::Permissions::from_mode(0o000)).unwrap();
        if std::fs::File::open(&kept).is_ok() {
            // a program that may read anything (root) cannot make the file unreadable: there is nothing to show
            return;
        }
    }
    let error = repair(&path, NOW).unwrap_err();
    assert!(error.contains("could not be read to compare") && error.contains("nothing was changed"), "{error}");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&kept, std::fs::Permissions::from_mode(0o600)).unwrap();
    }
    assert_eq!(std::fs::read(&path).unwrap(), broken, "the log is as it was");
}

#[test]
fn a_repair_whose_new_log_could_not_be_put_in_place_says_so_and_leaves_the_log_as_it_was() {
    // a folder stands where the new file beside the log is made, so that putting a new log in place fails, as a full disk would
    for broken_by in ["a changed record", "an unfinished line"] {
        let dir = Dir::new(&format!("not-replaced-{}", broken_by.len()));
        let (path, bytes) = if broken_by == "a changed record" {
            let path = log_of(&dir, 3);
            let bytes = change_second_record(&path);
            (path, bytes)
        } else {
            let (path, _, _) = with_unfinished_line(&dir, 2, 25);
            let bytes = std::fs::read(&path).unwrap();
            (path, bytes)
        };
        std::fs::create_dir_all(dir.folder().join("audit.jsonl.repairing")).unwrap();
        let error = repair(&path, NOW).unwrap_err();
        assert!(error.contains("could not be replaced") && error.contains("nothing was changed"), "{broken_by}: {error}");
        assert_eq!(std::fs::read(&path).unwrap(), bytes, "{broken_by}: the log is as it was");
    }
}
