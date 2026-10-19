// The data bridge must open Dream Studio's SQLite read-only and be testable
// against a copy of the database, never the live file. This needs
// `open_db_at(&Path)` in commands::db and `commands` exported from the lib.

use dream_command_lib::commands::db::open_db_at;
use rusqlite::Connection;
use std::path::PathBuf;

fn temp_db(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("dream-command-{}-{}.db", name, std::process::id()));
    let _ = std::fs::remove_file(&path);
    let conn = Connection::open(&path).expect("create temp db");
    conn.execute_batch("CREATE TABLE t (x INTEGER); INSERT INTO t VALUES (1);")
        .expect("seed temp db");
    path
}

#[test]
fn read_only_open_rejects_writes() {
    let path = temp_db("readonly");
    let conn = open_db_at(&path).expect("open read-only");

    let read: i64 = conn.query_row("SELECT x FROM t", [], |r| r.get(0)).expect("read");
    assert_eq!(read, 1);

    let write = conn.execute("INSERT INTO t VALUES (2)", []);
    assert!(write.is_err(), "a write through the bridge must fail");
}

#[test]
fn missing_database_is_a_clear_error() {
    let path = std::env::temp_dir().join("dream-command-does-not-exist.db");
    let _ = std::fs::remove_file(&path);

    let err = open_db_at(&path).expect_err("missing db must be an error");
    assert!(err.contains("not found"), "error should say the database was not found: {err}");
}
