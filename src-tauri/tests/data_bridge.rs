// The data bridge must open Dream Studio's SQLite read-only and be testable
// against a copy of the database, never the live file. This needs
// `open_db_at(&Path)` in commands::db and `commands` exported from the lib.

use dream_command_lib::commands::db::open_db_at;
use dream_command_lib::commands::intelligence::{freshness_state_at, list_capabilities, list_evidence};
use dream_command_lib::commands::status::{adapter_state_from_role, iso_utc};
use dream_command_lib::commands::projects::{list_approvals, list_projects, list_work_orders};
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

// The real Dream Studio schema (columns trimmed to what the bridge reads). The queries
// previously targeted ds_projects / ds_work_orders / ds_milestones, which do not exist.
fn real_schema_db(name: &str) -> Connection {
    let path = std::env::temp_dir().join(format!("dream-command-{}-{}.db", name, std::process::id()));
    let _ = std::fs::remove_file(&path);
    let conn = Connection::open(&path).expect("create temp db");
    conn.execute_batch(
        "CREATE TABLE business_projects (project_id TEXT, name TEXT, description TEXT, status TEXT, updated_at TEXT);
         CREATE TABLE business_milestones (milestone_id TEXT, project_id TEXT, title TEXT, status TEXT, created_at TEXT, order_index INTEGER);
         CREATE TABLE business_work_orders (work_order_id TEXT, project_id TEXT, milestone_id TEXT, title TEXT, status TEXT,
                                            work_order_type TEXT, block_reason TEXT, updated_at TEXT, last_updated_at TEXT, created_at TEXT);
         INSERT INTO business_projects VALUES ('p1','Alpha','Alpha project','active','2026-10-19 10:00:00');
         INSERT INTO business_projects VALUES ('p2','Gone','','deleted','2026-10-01 10:00:00');
         INSERT INTO business_milestones VALUES ('m1','p1','Done milestone','complete','2026-09-01',0);
         INSERT INTO business_milestones VALUES ('m2','p1','Current milestone','pending','2026-09-02',1);
         INSERT INTO business_work_orders (work_order_id, project_id, milestone_id, title, status, work_order_type, block_reason, updated_at) VALUES ('w1','p1','m2','Open one','created','infrastructure',NULL,'2026-10-19 09:00:00');
         INSERT INTO business_work_orders (work_order_id, project_id, milestone_id, title, status, work_order_type, block_reason, updated_at) VALUES ('w2','p1','m2','Finished','closed','infrastructure',NULL,'2026-10-18 09:00:00');
         INSERT INTO business_work_orders (work_order_id, project_id, milestone_id, title, status, work_order_type, block_reason, updated_at) VALUES ('w3','p1','m2','Stuck','blocked','infrastructure','waiting on review','2026-10-17 09:00:00');
         INSERT INTO business_work_orders (work_order_id, project_id, milestone_id, title, status, work_order_type, block_reason, updated_at) VALUES ('w4','p1','m2','Dropped','cancelled','infrastructure',NULL,'2026-10-16 09:00:00');
         INSERT INTO business_work_orders (work_order_id, project_id, milestone_id, title, status, work_order_type, block_reason, updated_at) VALUES ('w5','p1','m2','Removed','deleted','infrastructure',NULL,'2026-10-15 09:00:00');",
    )
    .expect("seed real schema");
    conn
}

#[test]
fn projects_come_from_business_tables_and_skip_deleted() {
    let conn = real_schema_db("projects");
    let response = list_projects(&conn).expect("projects");

    assert_eq!(response.projects.len(), 1, "deleted projects are not listed");
    let alpha = &response.projects[0];
    assert_eq!(alpha.name, "Alpha");
    assert_eq!(alpha.room, "Current milestone", "room is the first milestone not complete or deleted");
    assert_eq!(alpha.phase, "active");
    assert!(alpha.signals.iter().any(|s| s.contains("2 open work orders")), "created and blocked count as open: {:?}", alpha.signals);
}

#[test]
fn work_orders_map_real_statuses_and_hide_retired_ones() {
    let conn = real_schema_db("workorders");
    let response = list_work_orders(&conn).expect("work orders");

    let state = |id: &str| response.work_orders.iter().find(|w| w.id == id).map(|w| w.state.clone());
    assert_eq!(state("w1").as_deref(), Some("draft"));
    let next = |id: &str| response.work_orders.iter().find(|w| w.id == id).map(|w| w.next_action.clone());
    assert_eq!(next("w1").as_deref(), Some("Run ds work-order start w1"), "the command names the work order");
    assert_eq!(state("w2").as_deref(), Some("approved_placeholder"));
    assert_eq!(state("w3").as_deref(), Some("blocked"));
    assert_eq!(state("w4"), None, "cancelled work orders are hidden");
    assert_eq!(state("w5"), None, "deleted work orders are hidden");
}

#[test]
fn approvals_are_the_blocked_work_orders_with_their_reason() {
    let conn = real_schema_db("approvals");
    let response = list_approvals(&conn).expect("approvals");

    assert_eq!(response.approvals.len(), 1);
    assert_eq!(response.approvals[0].work_order_id, "w3");
    assert_eq!(response.approvals[0].note, "waiting on review");
    assert_eq!(response.approvals[0].risk, "unknown", "Dream Studio has no risk rating, so none may be invented");
}

#[test]
fn a_missing_table_is_an_error_not_an_empty_list() {
    let path = temp_db("empty-schema"); // has only table t
    let conn = open_db_at(&path).expect("open");
    assert!(list_projects(&conn).is_err(), "a schema mismatch must surface, not look like no projects");
}

#[test]
fn freshness_is_computed_from_the_timestamp_age() {
    let now = 1_792_411_200; // 2026-10-19T12:00:00Z
    assert_eq!(freshness_state_at("2026-10-19 11:00:00", now), "fresh");
    assert_eq!(freshness_state_at("2026-10-12T12:00:00+00:00", now), "fresh", "exactly 7 days is still fresh");
    assert_eq!(freshness_state_at("2026-10-05 00:00:00", now), "watch");
    assert_eq!(freshness_state_at("2026-05-27 03:17:30", now), "stale");
    assert_eq!(freshness_state_at("", now), "unknown");
    assert_eq!(freshness_state_at("not a date", now), "unknown");
}

#[test]
fn all_open_work_orders_are_returned_even_with_null_timestamps() {
    let conn = real_schema_db("openwos");
    // 60 more open work orders whose updated_at is NULL (172 of 1073 real rows are), one with a NULL title.
    for i in 0..60 {
        let title = if i == 0 { "NULL".to_string() } else { format!("'Bulk {i}'") };
        conn.execute_batch(&format!(
            "INSERT INTO business_work_orders (work_order_id, project_id, milestone_id, title, status, work_order_type, block_reason, updated_at, last_updated_at, created_at)
             VALUES ('bulk{i}', 'p1', 'm2', {title}, 'created', 'infrastructure', NULL, NULL, '2026-10-0{} 10:00:00', '2026-09-01');",
            (i % 9) + 1
        ))
        .expect("seed bulk work order");
    }
    let response = list_work_orders(&conn).expect("a NULL title must not fail the route");

    let open = response.work_orders.iter().filter(|w| w.state == "draft").count();
    assert!(open >= 61, "every open work order is returned, not just the newest 50: got {open}");
    assert!(response.work_orders.iter().any(|w| w.id == "bulk0" && !w.title.is_empty()), "a NULL title gets a readable placeholder");
}

#[test]
fn evidence_covers_each_project_not_just_the_newest_handoffs() {
    let path = std::env::temp_dir().join(format!("dream-command-evidence-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let conn = Connection::open(&path).expect("create temp db");
    conn.execute_batch(
        "CREATE TABLE raw_handoffs (id INTEGER PRIMARY KEY, project_id TEXT, topic TEXT, next_action TEXT, created_at TEXT);",
    )
    .expect("schema");
    for i in 0..12 {
        conn.execute(
            "INSERT INTO raw_handoffs (project_id, topic, next_action, created_at) VALUES ('busy', ?1, '', ?2)",
            rusqlite::params![format!("busy {i}"), format!("2026-10-19 10:{:02}:00", i)],
        )
        .expect("seed");
    }
    conn.execute(
        "INSERT INTO raw_handoffs (project_id, topic, next_action, created_at) VALUES ('quiet', 'old quiet one', '', '2026-08-01 10:00:00')",
        [],
    )
    .expect("seed");

    let response = list_evidence(&conn).expect("evidence");
    assert!(response.evidence.iter().any(|e| e.project_id == "quiet"), "a quiet project still has its handoff listed");
    assert!(response.evidence.iter().filter(|e| e.project_id == "busy").count() <= 3, "at most 3 per project");
}

#[test]
fn capabilities_report_a_placeholder_when_there_is_no_skills_source() {
    let conn = real_schema_db("nocaps"); // has no reg_skills
    let response = list_capabilities(&conn).expect("a missing skills table is not an error");

    assert_eq!(response.capabilities.len(), 1);
    assert_eq!(response.capabilities[0].status, "placeholder");
    assert!(response.capabilities[0].summary.to_lowercase().contains("not available"), "{}", response.capabilities[0].summary);
}

#[test]
fn capabilities_come_from_the_skills_table_when_it_exists() {
    let conn = real_schema_db("withcaps");
    conn.execute_batch(
        "CREATE TABLE reg_skills (skill_id TEXT, pack TEXT, mode TEXT, description TEXT);
         INSERT INTO reg_skills VALUES ('s1','ds-core','think','Think it through');",
    )
    .expect("seed skills");
    let response = list_capabilities(&conn).expect("capabilities");

    assert_eq!(response.capabilities.len(), 1);
    assert_eq!(response.capabilities[0].name, "ds-core:think");
    assert_eq!(response.capabilities[0].status, "available");
}

#[test]
fn generated_at_is_iso_8601_utc() {
    assert_eq!(iso_utc(1_792_411_200), "2026-10-19T12:00:00Z");
    assert_eq!(iso_utc(0), "1970-01-01T00:00:00Z");
    assert_eq!(iso_utc(951_782_400), "2000-02-29T00:00:00Z"); // leap day
}

#[test]
fn adapter_state_is_unknown_until_it_can_be_detected() {
    // authority_role says what an adapter is for, not whether it is running.
    assert_eq!(adapter_state_from_role("projection"), "unknown");
    assert_eq!(adapter_state_from_role("executor"), "unknown");
    assert_eq!(adapter_state_from_role("disabled"), "offline");
}

#[test]
fn the_bridge_waits_for_a_busy_database() {
    use std::time::{Duration, Instant};
    // Rollback-journal mode: a writer holding an EXCLUSIVE lock makes readers get SQLITE_BUSY
    // unless they wait. Dream Studio writes this database while the app reads it.
    let path = temp_db("busy");
    let writer = Connection::open(&path).expect("writer");
    writer.execute_batch("BEGIN EXCLUSIVE;").expect("take the write lock");
    let release = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(400));
        writer.execute_batch("COMMIT;").expect("release the lock");
    });

    let started = Instant::now();
    let conn = open_db_at(&path).expect("open");
    let value: i64 = conn
        .query_row("SELECT x FROM t", [], |r| r.get(0))
        .expect("the read must wait for the lock instead of failing with SQLITE_BUSY");

    assert_eq!(value, 1);
    assert!(started.elapsed() >= Duration::from_millis(300), "it should have waited for the writer");
    release.join().expect("writer thread");
}
