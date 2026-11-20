// Tests of the path by which Dream Command writes to Dream Studio (work order 8ea9c051, ADR 0012). A real Dream Studio
// does not fail, hang or lie on demand, so most of these run a stand-in `ds`: a small program the test compiles itself
// with `rustc`, whose first argument after `--home <home>` says what it does. The stand-in is given to the code under
// test by path, never by the PATH, so these tests can run side by side. One test (ignored by default, run by hand) writes
// to a real Dream Studio in a throwaway home, reads the write back, and prints what it cost.
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use dream_command_lib::commands::ds_write::{row_exists, write_confirmed as confirmed_with_token, Confirmed, DreamStudio, Limits, WriteFailure};

const STANDIN: &str = r#"
use std::io::{Read, Write};
use std::process::Command;

fn append(path: &str, line: &str) {
    let mut file = std::fs::OpenOptions::new().create(true).append(true).open(path).expect("open the record");
    writeln!(file, "{line}").expect("write the record");
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // like the real one: `--home <home> <subcommand> ...`
    let mode = args.get(2).map(String::as_str).unwrap_or("");
    let file = args.get(3).cloned().unwrap_or_default();
    let text = args.get(4).cloned().unwrap_or_default();
    match mode {
        // writes what it was asked to write and says so
        "write" => {
            append(&file, &text);
            println!("{{\"ok\": true}}");
        }
        // says it wrote and writes nothing: Dream Studio defect 96f43f40
        "lie" => {
            println!("{{\"ok\": true, \"brief_id\": \"0000-claimed\"}}");
            eprintln!("[ds-ingestor] WARNING: a line on stderr");
        }
        "fail" => {
            println!("{{\"ok\": false, \"error\": \"no such thing\"}}");
            eprintln!("boom");
            std::process::exit(3);
        }
        // starts a helper that would write `file` in three seconds, and then never finishes
        "hang" => {
            let _ = Command::new(std::env::current_exe().unwrap()).args(["--home", "x", "later", &file]).spawn();
            std::thread::sleep(std::time::Duration::from_secs(600));
        }
        "later" => {
            std::thread::sleep(std::time::Duration::from_secs(3));
            let _ = std::fs::write(&file, "the helper ran");
        }
        // writes a lot to both streams, then exits with the code in `text`
        "flood" => {
            let line = "x".repeat(1023) + "\n";
            let out = std::io::stdout();
            let err = std::io::stderr();
            for _ in 0..10 * 1024 {
                // a reader that stops reading closes the pipe: that is a failure here, not something to ignore
                out.lock().write_all(line.as_bytes()).expect("stdout was closed on the command");
                err.lock().write_all(line.as_bytes()).expect("stderr was closed on the command");
            }
            std::process::exit(text.parse().unwrap_or(0));
        }
        // reads its input to the end, and only then writes: with an input that never ends it never writes
        "stdin" => {
            let mut input = Vec::new();
            let _ = std::io::stdin().read_to_end(&mut input);
            append(&file, &text);
            println!("{{\"ok\": true}}");
        }
        // says something with control characters in it: an escape sequence and a bell
        "ansi" => println!("{{\"ok\": true}} \u{1b}[31mred\u{7} bell"),
        // records every argument it got
        "args" => {
            append(&file, &format!("count={}", args.len()));
            for arg in &args {
                append(&file, &format!("[{arg}]"));
            }
            println!("{{\"ok\": true}}");
        }
        // exits at once with success, leaving a helper that holds its output open for a while
        "holder" => {
            let _ = Command::new(std::env::current_exe().unwrap()).args(["--home", "x", "sleep"]).spawn();
            println!("{{\"ok\": true}}");
        }
        "sleep" => std::thread::sleep(std::time::Duration::from_secs(8)),
        _ => {
            eprintln!("unknown mode");
            std::process::exit(64);
        }
    }
}
"#;

static STANDIN_PATH: OnceLock<PathBuf> = OnceLock::new();

fn standin() -> &'static Path {
    STANDIN_PATH.get_or_init(|| {
        let dir = std::env::temp_dir().join(format!("ds-write-standin-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let source = dir.join("standin.rs");
        std::fs::write(&source, STANDIN).unwrap();
        let target = dir.join(if cfg!(windows) { "ds.exe" } else { "ds" });
        let built = Command::new("rustc").args(["--edition", "2021", "-O"]).arg(&source).arg("-o").arg(&target).output().expect("rustc must be available to run these tests");
        assert!(built.status.success(), "the stand-in ds did not compile: {}", String::from_utf8_lossy(&built.stderr));
        target
    })
}

fn dream_studio() -> DreamStudio {
    DreamStudio::with_program(std::env::temp_dir().join("a-home-that-the-stand-in-ignores"), standin().to_path_buf()).expect("the stand-in is a file")
}

/// A path for one test's record, in the temp directory, that does not exist yet.
fn record(tag: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("ds-write-{}-{tag}.txt", std::process::id()));
    let _ = std::fs::remove_file(&path);
    path
}

fn slash(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

/// The words of a command, as the owned strings a write is built from.
fn words(args: &[&str]) -> Vec<String> {
    args.iter().map(|a| a.to_string()).collect()
}

/// Writes with the write's own token added as the last argument: most of these tests do not care about it.
fn write_confirmed(ds: &DreamStudio, limits: &Limits, args: &[&str], mut read_back: impl FnMut() -> Result<bool, String>) -> Result<Confirmed, WriteFailure> {
    confirmed_with_token(
        ds,
        limits,
        |token| {
            let mut with = words(args);
            with.push(token.to_string());
            with
        },
        |_| read_back(),
    )
}

fn quick() -> Limits {
    Limits { timeout: Duration::from_secs(20), read_back_wait: Duration::from_millis(400), read_back_poll: Duration::from_millis(20) }
}

/// A read-back that looks for `text` as a line of the record file: the stand-in's database.
fn shows(file: &Path, text: &str) -> impl FnMut() -> Result<bool, String> {
    let file = file.to_path_buf();
    let text = text.to_string();
    move || match std::fs::read_to_string(&file) {
        Ok(content) => Ok(content.lines().any(|line| line == text)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.to_string()),
    }
}

#[test]
fn a_write_that_the_read_back_shows_is_confirmed_and_what_it_cost_is_said() {
    let file = record("confirmed");
    let f = slash(&file);
    let done = write_confirmed(&dream_studio(), &quick(), &["write", &f, "the record"], shows(&file, "the record")).expect("confirmed");
    let _ = std::fs::remove_file(&file);
    assert_eq!(done.reads, 1, "the write was there at the first read");
    assert!(done.command_ms < 20_000, "{done:?}");
    // the cost is measured, not made up: starting a program takes a moment
    assert!(done.command_ms > 0 || done.read_back_ms == 0, "{done:?}");
}

#[test]
fn a_command_that_reports_success_and_wrote_nothing_is_not_confirmed_and_the_message_says_what_it_claimed() {
    // Dream Studio defect 96f43f40: `ds design-brief create` said it had created a brief and wrote no row
    let file = record("lie");
    let f = slash(&file);
    let began = Instant::now();
    let failure = write_confirmed(&dream_studio(), &quick(), &["lie", &f, "the record"], shows(&file, "the record")).expect_err("not confirmed");
    assert!(began.elapsed() >= quick().read_back_wait, "it gave up before the read-back wait was over");
    match &failure {
        WriteFailure::NotConfirmed { said } => {
            assert!(said.contains("0000-claimed"), "{said}");
            assert!(said.contains("a line on stderr"), "{said}");
        }
        other => panic!("{other:?}"),
    }
    let shown = failure.to_string();
    assert!(shown.contains("reported success") && shown.contains("shown as failed") && shown.contains("0000-claimed"), "{shown}");
}

#[test]
fn a_command_that_fails_is_a_failure_with_its_words_and_is_never_read_back() {
    let file = record("fails");
    let f = slash(&file);
    // the read-back would say yes, as if an earlier record were there: a failed write must not be read back at all
    let mut asked = 0;
    let failure = write_confirmed(&dream_studio(), &quick(), &["fail", &f], || {
        asked += 1;
        Ok(true)
    })
    .expect_err("failed");
    assert_eq!(asked, 0, "a failed command was read back");
    match &failure {
        WriteFailure::CommandFailed { code, said } => {
            assert_eq!(*code, Some(3));
            assert!(said.contains("no such thing") && said.contains("boom"), "{said}");
            // the verdict on stdout comes before the warnings on stderr
            assert!(said.find("no such thing") < said.find("boom"), "{said}");
        }
        other => panic!("{other:?}"),
    }
    assert!(failure.to_string().contains("exit code 3"), "{failure}");
}

#[test]
fn a_write_that_shows_late_is_confirmed_by_a_later_read_and_one_that_never_shows_is_not() {
    let file = record("late");
    let f = slash(&file);
    let mut reads = 0;
    let done = write_confirmed(&dream_studio(), &quick(), &["write", &f, "late one"], || {
        reads += 1;
        Ok(reads >= 3)
    })
    .expect("confirmed");
    assert_eq!((done.reads, reads), (3, 3));
    // a limit of zero still reads once
    let none = Limits { read_back_wait: Duration::ZERO, ..quick() };
    let mut once = 0;
    let failure = write_confirmed(&dream_studio(), &none, &["write", &f, "again"], || {
        once += 1;
        Ok(false)
    })
    .expect_err("not confirmed");
    let _ = std::fs::remove_file(&file);
    assert_eq!(once, 1);
    assert!(matches!(failure, WriteFailure::NotConfirmed { .. }), "{failure:?}");
}

#[test]
fn a_read_back_that_cannot_read_is_a_failure_of_its_own_kind_and_a_passing_error_is_not_one() {
    let file = record("unreadable");
    let f = slash(&file);
    let failure = write_confirmed(&dream_studio(), &quick(), &["write", &f, "x"], || Err("the database is locked".to_string())).expect_err("failed");
    match &failure {
        WriteFailure::ReadBackFailed { error, said } => {
            assert_eq!(error, "the database is locked");
            assert!(said.contains("\"ok\": true"), "what ds said is kept: {said}");
        }
        other => panic!("{other:?}"),
    }
    assert!(failure.to_string().contains("could not be read back") && failure.to_string().contains("the database is locked"), "{failure}");
    // an error once, and then the write shows: it is confirmed
    let mut reads = 0;
    let done = write_confirmed(&dream_studio(), &quick(), &["write", &f, "y"], || {
        reads += 1;
        if reads == 1 {
            Err("busy".to_string())
        } else {
            Ok(true)
        }
    })
    .expect("confirmed");
    let _ = std::fs::remove_file(&file);
    assert_eq!(done.reads, 2);
    // and the last answer decides: a read that fails and then says no is not confirmed, and not "unreadable" either
    let mut turn = 0;
    let last = slash(&record("last"));
    let failure = write_confirmed(&dream_studio(), &quick(), &["write", &last, "z"], || {
        turn += 1;
        if turn == 1 {
            Err("busy".to_string())
        } else {
            Ok(false)
        }
    })
    .expect_err("not confirmed");
    assert!(matches!(failure, WriteFailure::NotConfirmed { .. }), "{failure:?}");
}

#[test]
fn a_command_that_does_not_finish_is_ended_with_everything_it_started() {
    let file = record("hang");
    let f = slash(&file);
    let limits = Limits { timeout: Duration::from_millis(700), ..quick() };
    let began = Instant::now();
    let failure = write_confirmed(&dream_studio(), &limits, &["hang", &f], || panic!("a command that did not finish was read back")).expect_err("timed out");
    assert!(matches!(failure, WriteFailure::TimedOut { .. }), "{failure:?}");
    assert!(began.elapsed() < Duration::from_secs(10), "{:?}", began.elapsed());
    assert!(failure.to_string().contains("may or may not have happened"), "{failure}");
    // the helper the command started would write the file after three seconds, if it were still running
    std::thread::sleep(Duration::from_secs(5));
    let survived = file.exists();
    let _ = std::fs::remove_file(&file);
    assert!(!survived, "a helper the command started was left running");
}

#[test]
fn a_flood_of_output_neither_blocks_the_command_nor_fills_memory_and_the_message_stays_short() {
    let file = record("flood");
    let f = slash(&file);
    // exits with failure after 10 MB on each stream: the command was not blocked on a full pipe, and what is said is cut
    let failure = write_confirmed(&dream_studio(), &quick(), &["flood", &f, "3"], || Ok(true)).expect_err("failed");
    match &failure {
        WriteFailure::CommandFailed { code, said } => {
            assert_eq!(*code, Some(3));
            assert!(said.chars().count() <= 403, "{} characters", said.chars().count());
            assert!(said.ends_with("..."), "{said}");
        }
        other => panic!("{other:?}"),
    }
    // and the same flood from a command that succeeds is not a failure by itself
    let done = write_confirmed(&dream_studio(), &quick(), &["flood", &f, "0"], || Ok(true)).expect("confirmed");
    assert_eq!(done.reads, 1);
}

#[test]
fn the_arguments_reach_the_command_exactly_after_home_and_no_shell_reads_them() {
    let file = record("args");
    let f = slash(&file);
    let hostile = ["$(touch pwned)", "a b  c", "semi;colon && echo no", "quote\"s and 'single'", "%PATH% `tick`", "é — ü", "-x", "line one\nline two"];
    let mut args = vec!["args", f.as_str()];
    args.extend(hostile);
    let ds = DreamStudio::with_program(PathBuf::from("a-home"), standin().to_path_buf()).unwrap();
    write_confirmed(&ds, &quick(), &args, shows(&file, "count=13")).expect("confirmed");
    let record_text = std::fs::read_to_string(&file).unwrap();
    let _ = std::fs::remove_file(&file);
    let lines: Vec<&str> = record_text.lines().collect();
    // `--home <home>` first, then the subcommand and its arguments, one each, as given
    assert_eq!(&lines[..5], ["count=13", "[--home]", "[a-home]", "[args]", &format!("[{f}]")], "{lines:?}");
    for expected in &hostile[..7] {
        assert!(lines.contains(&format!("[{expected}]").as_str()), "{expected:?} did not arrive as one argument: {lines:?}");
    }
    assert!(!Path::new("pwned").exists(), "a shell ran an argument");
}

#[test]
fn a_program_that_holds_the_output_open_after_the_command_exits_does_not_hold_the_write() {
    let file = record("holder");
    let f = slash(&file);
    let began = Instant::now();
    let done = write_confirmed(&dream_studio(), &quick(), &["holder", &f], || Ok(true)).expect("confirmed");
    // the helper holds the pipe for eight seconds; the write waits for the output a moment, not for the helper
    assert!(began.elapsed() < Duration::from_secs(6), "{:?}", began.elapsed());
    assert_eq!(done.reads, 1);
    // the command exited at once; the wait for its output is not part of what the command took
    assert!(done.command_ms < 1500, "{done:?}");
}

#[test]
fn a_dream_studio_that_is_not_there_is_a_failure_and_nothing_is_started() {
    let nowhere = std::env::temp_dir().join(format!("ds-write-{}-nowhere", std::process::id()));
    let missing = DreamStudio::with_program(nowhere.clone(), nowhere.join("ds.exe")).expect_err("no such file");
    assert!(matches!(missing, WriteFailure::DreamStudioMissing(_)), "{missing:?}");
    assert!(missing.to_string().contains("nothing was written"), "{missing}");
    // a directory is not a command line
    let directory = DreamStudio::with_program(nowhere.clone(), std::env::temp_dir()).expect_err("a directory");
    assert!(matches!(directory, WriteFailure::DreamStudioMissing(_)), "{directory:?}");
    // a home with no installation in it
    let empty = std::env::temp_dir().join(format!("ds-write-{}-empty-home", std::process::id()));
    std::fs::create_dir_all(&empty).unwrap();
    let uninstalled = DreamStudio::in_home(empty.clone()).expect_err("not installed");
    let _ = std::fs::remove_dir_all(&empty);
    assert!(matches!(uninstalled, WriteFailure::DreamStudioMissing(_)), "{uninstalled:?}");
    // an installation lays its command line out as the venv has it
    let home = std::env::temp_dir().join(format!("ds-write-{}-installed-home", std::process::id()));
    let scripts = home.join("app").join("current").join("venv").join(if cfg!(windows) { "Scripts" } else { "bin" });
    std::fs::create_dir_all(&scripts).unwrap();
    let program = scripts.join(if cfg!(windows) { "ds.exe" } else { "ds" });
    std::fs::write(&program, "not really a program").unwrap();
    let found = DreamStudio::in_home(home.clone());
    let _ = std::fs::remove_dir_all(&home);
    assert_eq!(found.expect("found").home(), home.as_path());
}

#[test]
fn a_program_the_system_will_not_start_is_a_failure_that_says_so() {
    let text = std::env::temp_dir().join(format!("ds-write-{}-not-a-program.txt", std::process::id()));
    std::fs::write(&text, "just text").unwrap();
    // a file, so it is accepted as installed; running it is refused by the system
    let ds = DreamStudio::with_program(std::env::temp_dir(), text.clone()).unwrap();
    let failure = write_confirmed(&ds, &quick(), &["write", "x"], || Ok(true)).expect_err("not started");
    let _ = std::fs::remove_file(&text);
    assert!(matches!(failure, WriteFailure::NotStarted(_)), "{failure:?}");
}

#[test]
fn no_command_named_is_refused_and_starts_nothing() {
    for args in [&[][..], &[""][..]] {
        let failure = confirmed_with_token(&dream_studio(), &quick(), |_| words(args), |_| panic!("read back a write that was never started")).expect_err("refused");
        assert_eq!(failure, WriteFailure::NotStarted("no Dream Studio command was named".into()));
    }
}

#[test]
fn row_exists_reads_a_database_file_read_only_and_cannot_write_to_it() {
    let path = std::env::temp_dir().join(format!("ds-write-{}-readback.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    {
        let writer = rusqlite::Connection::open(&path).unwrap();
        writer.execute_batch("CREATE TABLE notes (name TEXT, version INTEGER); INSERT INTO notes VALUES ('one', 1);").unwrap();
    }
    assert_eq!(row_exists(&path, "SELECT 1 FROM notes WHERE name = ?1 AND version = ?2", &[&"one", &1]), Ok(true));
    assert_eq!(row_exists(&path, "SELECT 1 FROM notes WHERE name = ?1 AND version = ?2", &[&"one", &2]), Ok(false));
    assert_eq!(row_exists(&path, "SELECT 1 FROM notes WHERE name = ?1", &[&"two"]), Ok(false));
    // a query that is not valid, and one that tries to write, are errors, and the table is as it was
    assert!(row_exists(&path, "SELECT FROM", &[]).is_err());
    assert!(row_exists(&path, "INSERT INTO notes VALUES ('smuggled', 9)", &[]).is_err());
    assert_eq!(row_exists(&path, "SELECT 1 FROM notes WHERE name = 'smuggled'", &[]), Ok(false));
    // a database that is not there is an error, not "not found yet"
    let gone = std::env::temp_dir().join(format!("ds-write-{}-gone.db", std::process::id()));
    assert!(row_exists(&gone, "SELECT 1", &[]).unwrap_err().contains("not found"));
    let _ = std::fs::remove_file(&path);
}

#[test]
fn an_earlier_record_with_the_same_name_confirms_a_write_that_never_happened_unless_the_read_back_looks_for_the_token() {
    // yesterday's record, and a command that says it created the same name and creates nothing (the shape of defect 96f43f40)
    let file = record("stale");
    std::fs::write(&file, "brief-one\n").unwrap();
    let f = slash(&file);
    // a read-back for the name alone is fooled: the module cannot make a read-back specific, which is why it lends a token
    let mut name_only = shows(&file, "brief-one");
    let fooled = confirmed_with_token(&dream_studio(), &quick(), |t| words(&["lie", &f, &format!("brief-one {t}")]), |_| name_only()).expect("the name-only read-back is fooled");
    assert_eq!(fooled.reads, 1);
    // looking for what only this write can leave (the name and the token), the same lie is caught
    let failure = confirmed_with_token(&dream_studio(), &quick(), |t| words(&["lie", &f, &format!("brief-one {t}")]), |t| shows(&file, &format!("brief-one {t}"))()).expect_err("not confirmed");
    assert!(matches!(failure, WriteFailure::NotConfirmed { .. }), "{failure:?}");
    // and the honest command, read back the same way, is confirmed
    confirmed_with_token(&dream_studio(), &quick(), |t| words(&["write", &f, &format!("brief-one {t}")]), |t| shows(&file, &format!("brief-one {t}"))()).expect("confirmed");
    let _ = std::fs::remove_file(&file);
}

#[test]
fn a_write_whose_arguments_do_not_carry_its_token_is_not_started() {
    let file = record("no-token");
    let f = slash(&file);
    let failure = confirmed_with_token(&dream_studio(), &quick(), |_| words(&["write", &f, "the record"]), |_| panic!("read back a write that was not started")).expect_err("refused");
    assert!(matches!(&failure, WriteFailure::NotStarted(why) if why.contains("token")), "{failure:?}");
    assert!(!file.exists(), "the command ran although its arguments did not carry the token");
    // a token that is part of a longer argument counts: the caller decides where it goes
    confirmed_with_token(&dream_studio(), &quick(), |t| words(&["write", &f, &format!("prefix-{t}-suffix")]), |t| shows(&file, &format!("prefix-{t}-suffix"))()).expect("confirmed");
    let _ = std::fs::remove_file(&file);
}

#[test]
fn tokens_are_unique_across_writes_and_threads_and_only_the_write_makes_them() {
    // the only way to get a token is to be lent one by a write, so the tokens are collected from the writes themselves
    let handles: Vec<_> = (0..4)
        .map(|n| {
            std::thread::spawn(move || {
                let mut seen = Vec::new();
                for i in 0..20 {
                    let file = record(&format!("unique-{n}-{i}"));
                    let f = slash(&file);
                    confirmed_with_token(
                        &dream_studio(),
                        &quick(),
                        |t| {
                            seen.push(t.to_string());
                            words(&["write", &f, &t.to_string()])
                        },
                        |_| Ok(true),
                    )
                    .expect("confirmed");
                    let _ = std::fs::remove_file(&file);
                }
                seen
            })
        })
        .collect();
    let mut seen = std::collections::HashSet::new();
    let mut total = 0;
    for handle in handles {
        for token in handle.join().unwrap() {
            total += 1;
            seen.insert(token);
        }
    }
    assert_eq!((total, seen.len()), (80, 80));
}

#[test]
fn thousands_of_tokens_made_as_fast_as_they_can_be_are_all_different() {
    // a write that is not started (its arguments do not carry the token) makes a token and runs nothing, so thousands can be
    // made in the time the clock alone would hand several of them the same reading: only the counter keeps them apart
    let handles: Vec<_> = (0..4)
        .map(|_| {
            std::thread::spawn(|| {
                let mut seen = Vec::new();
                for _ in 0..2000 {
                    let refused = confirmed_with_token(
                        &dream_studio(),
                        &quick(),
                        |t| {
                            seen.push(t.to_string());
                            words(&["write", "an-argument-without-the-token"])
                        },
                        |_| panic!("read back a write that was not started"),
                    );
                    assert!(matches!(refused, Err(WriteFailure::NotStarted(_))));
                }
                seen
            })
        })
        .collect();
    let mut seen = std::collections::HashSet::new();
    let mut total = 0;
    for handle in handles {
        for token in handle.join().unwrap() {
            total += 1;
            seen.insert(token);
        }
    }
    assert_eq!((total, seen.len()), (8000, 8000));
}

#[test]
fn a_read_back_that_never_shows_is_repeated_at_the_poll_interval_and_not_in_a_tight_loop() {
    let file = record("poll");
    let f = slash(&file);
    let limits = Limits { read_back_wait: Duration::from_millis(400), read_back_poll: Duration::from_millis(50), ..quick() };
    let mut reads = 0;
    let failure = write_confirmed(&dream_studio(), &limits, &["write", &f, "x"], || {
        reads += 1;
        Ok(false)
    })
    .expect_err("not confirmed");
    let _ = std::fs::remove_file(&file);
    assert!(matches!(failure, WriteFailure::NotConfirmed { .. }), "{failure:?}");
    // about one read every 50 ms for 400 ms: neither one read, nor thousands
    assert!((3..=12).contains(&reads), "{reads} reads");
}

#[test]
fn what_a_command_said_has_its_control_characters_removed() {
    let file = record("ansi");
    let f = slash(&file);
    let failure = write_confirmed(&dream_studio(), &quick(), &["ansi", &f], || Ok(false)).expect_err("not confirmed");
    match &failure {
        WriteFailure::NotConfirmed { said } => {
            assert!(said.contains("red") && said.contains("bell"), "{said:?}");
            assert!(!said.chars().any(char::is_control), "{said:?}");
        }
        other => panic!("{other:?}"),
    }
    assert!(!failure.to_string().chars().any(char::is_control), "{failure}");
}

#[test]
fn row_exists_on_a_locked_database_gives_up_in_about_a_second_and_says_it_is_locked() {
    let path = std::env::temp_dir().join(format!("ds-write-{}-locked.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let holder = rusqlite::Connection::open(&path).unwrap();
    holder.execute_batch("CREATE TABLE notes (name TEXT); INSERT INTO notes VALUES ('one'); BEGIN EXCLUSIVE;").unwrap();
    let began = Instant::now();
    let error = row_exists(&path, "SELECT 1 FROM notes WHERE name = 'one'", &[]).expect_err("the database is locked");
    let waited = began.elapsed();
    drop(holder);
    let _ = std::fs::remove_file(&path);
    // the dashboard's own connections wait ten seconds; a read-back that did would make the read-back wait mean nothing
    assert!(waited < Duration::from_secs(5), "{waited:?}");
    assert!(error.contains("locked"), "{error}");
    assert!(!error.contains("not valid"), "a lock was called a bad query: {error}");
}

#[test]
fn a_write_that_carries_another_writes_token_is_not_started() {
    // the check is for this write's own token, not for anything that looks like one
    let file = record("other-token");
    let f = slash(&file);
    // a first write, whose token is kept as text (the only form a caller can keep it in)
    let mut other = String::new();
    confirmed_with_token(
        &dream_studio(),
        &quick(),
        |t| {
            other = t.to_string();
            words(&["write", &f, &t.to_string()])
        },
        |_| Ok(true),
    )
    .expect("the first write");
    std::fs::remove_file(&file).unwrap();
    let failure = confirmed_with_token(&dream_studio(), &quick(), |_| words(&["write", &f, &format!("record {other}")]), |_| panic!("read back a write that was not started")).expect_err("refused");
    assert!(matches!(&failure, WriteFailure::NotStarted(why) if why.contains("token")), "{failure:?}");
    assert!(!file.exists(), "the command ran with another write's token");
    // a made-up token of the same shape is no better
    let failure = confirmed_with_token(&dream_studio(), &quick(), |_| words(&["write", &f, "dc-0-0-0"]), |_| panic!("read back a write that was not started")).expect_err("refused");
    assert!(matches!(failure, WriteFailure::NotStarted(_)), "{failure:?}");
    assert!(!file.exists());
}

/// The child half of `the_command_is_given_no_input_even_when_the_app_has_one`: it does something only when it is asked to,
/// by the test that starts it with an open pipe as its own input.
#[test]
fn stdin_child_runs_only_when_asked() {
    if std::env::var_os("DS_WRITE_STDIN_CHILD").is_none() {
        return;
    }
    let file = record("stdin-child");
    let f = slash(&file);
    let limits = Limits { timeout: Duration::from_secs(4), ..quick() };
    // a command that reads its input to the end before it writes: with the app's input it would wait for ever
    let done = write_confirmed(&dream_studio(), &limits, &["stdin", &f, "wrote after its input ended"], shows(&file, "wrote after its input ended"));
    let _ = std::fs::remove_file(&file);
    done.expect("the command was given the app's own input and waited for it");
}

#[test]
fn the_command_is_given_no_input_even_when_the_app_has_one() {
    // The app's own input can be an open pipe, a terminal, anything that never ends. Run the write in a child test process
    // whose input is a pipe nobody writes to or closes: a command given that input would wait for it, and one given none
    // sees the end of its input at once.
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["stdin_child_runs_only_when_asked", "--exact", "--nocapture", "--test-threads=1"])
        .env("DS_WRITE_STDIN_CHILD", "1")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("start the child test");
    let held_open = child.stdin.take();
    let deadline = Instant::now() + Duration::from_secs(60);
    let status = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break status;
        }
        if Instant::now() > deadline {
            let _ = child.kill();
            panic!("the child test did not finish");
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    drop(held_open);
    let mut out = String::new();
    let mut err = String::new();
    std::io::Read::read_to_string(&mut child.stdout.take().unwrap(), &mut out).unwrap();
    std::io::Read::read_to_string(&mut child.stderr.take().unwrap(), &mut err).unwrap();
    assert!(out.contains("1 passed"), "the child test did not run: {out} {err}");
    assert!(status.success(), "the command waited for the app's input: {out} {err}");
}

/// Writes to a real Dream Studio, in a home of its own so the owner's authority is untouched, and reads each write back
/// from its database file. Ignored by default: it needs the installed Dream Studio, and it takes seconds. Run by hand:
/// `cargo test --test ds_write -- --ignored --nocapture` and keep the printed costs.
#[test]
#[ignore = "needs the installed Dream Studio; run by hand to measure the cost of a write"]
fn a_real_write_is_confirmed_by_reading_the_database_and_costs_this_much() {
    let installed = DreamStudio::locate().expect("Dream Studio is installed for this user");
    let home = std::env::temp_dir().join(format!("ds-write-{}-real-home", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home).unwrap();
    let ds = DreamStudio::with_program(home.clone(), installed_program(&installed)).expect("the installed command line");
    let database = home.join("state").join("files.db");
    let mut costs: Vec<Confirmed> = Vec::new();
    for n in 0..10 {
        let content = format!("probe {n}");
        let done = confirmed_with_token(
            &ds,
            &Limits::default(),
            |t| words(&["files", "write", &format!("write-path/probe-{n}-{t}.md"), "--category", "planning", "--content", &content]),
            |t| {
                let name = format!("write-path/probe-{n}-{t}.md");
                row_exists(&database, "SELECT 1 FROM ds_files WHERE name = ?1 AND category = 'planning'", &[&name])
            },
        )
        .unwrap_or_else(|e| panic!("write {n} was not confirmed: {e}"));
        println!("write {n}: command {} ms, read-back {} ms after {} read(s)", done.command_ms, done.read_back_ms, done.reads);
        costs.push(done);
    }
    // and a write the real Dream Studio refuses is a failure, not a success
    let refused = write_confirmed(&ds, &Limits::default(), &["files", "write", "x", "--category", "not-a-category"], || Ok(true)).expect_err("refused");
    println!("refused: {refused}");
    assert!(matches!(refused, WriteFailure::CommandFailed { .. }), "{refused:?}");
    let mut commands: Vec<u64> = costs.iter().map(|c| c.command_ms).collect();
    commands.sort_unstable();
    // ten values: the median is the mean of the middle two
    let middle = (commands[commands.len() / 2 - 1] + commands[commands.len() / 2]) / 2;
    println!("command ms: min {} median {} (the middle two are {} and {}) max {}", commands[0], middle, commands[commands.len() / 2 - 1], commands[commands.len() / 2], commands[commands.len() - 1]);
    let _ = std::fs::remove_dir_all(&home);
}

fn installed_program(installed: &DreamStudio) -> PathBuf {
    installed.home().join("app").join("current").join("venv").join(if cfg!(windows) { "Scripts" } else { "bin" }).join(if cfg!(windows) { "ds.exe" } else { "ds" })
}
