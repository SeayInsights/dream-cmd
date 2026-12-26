// The data bridge must open Dream Studio's SQLite read-only and be testable
// against a copy of the database, never the live file. This needs
// `open_db_at(&Path)` in commands::db and `commands` exported from the lib.

use dream_command_lib::commands::db::{now_epoch_secs, open_db_at};
use dream_command_lib::commands::intelligence::get_freshness;
use dream_command_lib::commands::status::get_status;
use dream_command_lib::commands::intelligence::{
    build_contract_atlas, freshness_state_at, list_capabilities, list_evidence, list_freshness,
    parse_epoch_secs,
};
use dream_command_lib::commands::status::{adapter_state_from_role, build_status, iso_utc};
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
    assert_eq!(alpha.path, None, "older project schemas have no registered path");
    assert_eq!(alpha.room, "Current milestone", "room is the first milestone not complete or deleted");
    assert_eq!(alpha.phase, "active");
    assert!(alpha.signals.iter().any(|s| s.contains("2 open work orders")), "created and blocked count as open: {:?}", alpha.signals);
}

#[test]
fn projects_expose_the_registered_path_without_changing_its_value() {
    let conn = real_schema_db("project-path");
    conn.execute_batch("ALTER TABLE business_projects ADD COLUMN project_path TEXT;
                        UPDATE business_projects SET project_path = 'C:/work/alpha' WHERE project_id = 'p1';")
        .expect("register path");
    let response = list_projects(&conn).expect("projects");
    assert_eq!(response.projects[0].path.as_deref(), Some("C:/work/alpha"));
}

#[test]
fn work_orders_map_real_statuses_and_hide_retired_ones() {
    let conn = real_schema_db("workorders");
    let response = list_work_orders(&conn).expect("work orders");

    let state = |id: &str| response.work_orders.iter().find(|w| w.id == id).map(|w| w.state.clone());
    assert_eq!(state("w1").as_deref(), Some("draft"));
    let next = |id: &str| response.work_orders.iter().find(|w| w.id == id).map(|w| w.next_action.clone());
    assert_eq!(next("w1").as_deref(), Some("Not started"));
    assert_eq!(state("w2").as_deref(), Some("approved_placeholder"));
    assert_eq!(state("w3").as_deref(), Some("blocked"));
    assert_eq!(state("w4"), None, "cancelled work orders are hidden");
    assert_eq!(state("w5"), None, "deleted work orders are hidden");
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

    let skills = response.capabilities.iter().find(|c| c.id == "skills-registry").expect("the skills registry is listed");
    assert_eq!(skills.status, "placeholder");
    assert!(skills.summary.to_lowercase().contains("not available"), "{}", skills.summary);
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
    // Pin rollback-journal mode explicitly so this test means the same whatever temp_db does.
    Connection::open(&path)
        .expect("setup")
        .execute_batch("PRAGMA journal_mode=DELETE;")
        .expect("rollback-journal mode");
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

// ---- Strengthened after the Dream Studio review lanes (2026-10-19): each test below
// goes red when the behaviour it names is broken.

fn flow_db(name: &str) -> Connection {
    let path = std::env::temp_dir().join(format!("dream-command-{}-{}.db", name, std::process::id()));
    let _ = std::fs::remove_file(&path);
    let conn = Connection::open(&path).expect("create temp db");
    conn.execute_batch(
        "CREATE TABLE business_projects (project_id TEXT, name TEXT, description TEXT, status TEXT, updated_at TEXT);
         CREATE TABLE business_milestones (milestone_id TEXT, project_id TEXT, title TEXT, status TEXT, created_at TEXT, order_index INTEGER);
         CREATE TABLE business_work_orders (work_order_id TEXT, project_id TEXT, milestone_id TEXT, title TEXT, status TEXT,
                                            work_order_type TEXT, block_reason TEXT, updated_at TEXT, last_updated_at TEXT, created_at TEXT);
         INSERT INTO business_projects VALUES ('p1','Flow','Flow summary','active','2026-10-19 10:00:00');
         INSERT INTO business_projects VALUES ('p2','QuietOpen','','active','2026-10-18 10:00:00');
         INSERT INTO business_projects VALUES ('p3','Idle','','active','2026-10-17 10:00:00');
         INSERT INTO business_projects VALUES ('p4','Paused','','paused','2026-10-01 10:00:00');
         INSERT INTO business_projects VALUES ('p6','Archived','','archived','2026-09-01 10:00:00');
         INSERT INTO business_work_orders VALUES ('z1','p4','m9','Paused open','created','infrastructure',NULL,NULL,'2026-10-01 04:00:00','2026-09-01');
         INSERT INTO business_milestones VALUES ('m0','p1','Deleted one','deleted','2026-01-01',0);
         INSERT INTO business_milestones VALUES ('m2','p1','Second','pending','2026-02-01',2);
         INSERT INTO business_milestones VALUES ('m1','p1','First real','pending','2026-03-01',1);
         INSERT INTO business_work_orders VALUES ('f1','p1','m1','In progress','in_progress','infrastructure',NULL,NULL,'2026-10-19 09:00:00','2026-09-01');
         INSERT INTO business_work_orders VALUES ('f2','p1','m1','In review','in_review','infrastructure',NULL,NULL,'2026-10-19 08:00:00','2026-09-01');
         INSERT INTO business_work_orders VALUES ('f3','p1','m1','Pushed','pushed','infrastructure',NULL,NULL,'2026-10-19 07:00:00','2026-09-01');
         INSERT INTO business_work_orders VALUES ('f4','p1','m1','CI issues','ci_issues','infrastructure',NULL,NULL,'2026-10-19 06:00:00','2026-09-01');
         INSERT INTO business_work_orders VALUES ('f5','p1','m1','Blocked','blocked','infrastructure','waiting on review',NULL,'2026-10-19 05:00:00','2026-09-01');
         INSERT INTO business_work_orders VALUES ('f6','p1','m1','Created','created','infrastructure',NULL,NULL,'2026-10-19 04:00:00','2026-09-01');
         INSERT INTO business_work_orders VALUES ('q1','p2','m9','Only open','created','infrastructure',NULL,NULL,'2026-10-18 04:00:00','2026-09-01');",
    )
    .expect("seed flow db");
    conn
}

#[test]
fn every_in_flight_status_counts_as_open_and_maps_to_its_state() {
    let conn = flow_db("inflight");
    let projects = list_projects(&conn).expect("projects");
    let flow = projects.projects.iter().find(|p| p.id == "p1").expect("p1");
    assert!(flow.signals.iter().any(|s| s.contains("6 open work orders")), "{:?}", flow.signals);
    assert_eq!(flow.room, "First real", "lowest order_index among milestones that are neither complete nor deleted");

    let wos = list_work_orders(&conn).expect("work orders");
    let get = |id: &str| wos.work_orders.iter().find(|w| w.id == id).unwrap_or_else(|| panic!("{id} missing"));
    // The recorded status is carried as-is, so the UI never shows a flattened label.
    assert_eq!((get("f1").state.as_str(), get("f1").status.as_str()), ("draft", "in_progress"));
    assert_eq!((get("f2").state.as_str(), get("f2").status.as_str()), ("ready_for_review", "in_review"));
    assert_eq!((get("f3").state.as_str(), get("f3").status.as_str()), ("ready_for_review", "pushed"));
    assert_eq!((get("f4").state.as_str(), get("f4").status.as_str()), ("ready_for_review", "ci_issues"));
    assert_eq!((get("f5").state.as_str(), get("f5").status.as_str()), ("blocked", "blocked"));
    assert_eq!((get("f6").state.as_str(), get("f6").status.as_str()), ("draft", "created"));
    // Next-action text states facts only; no column records a recommended action.
    assert_eq!(get("f1").next_action, "in_progress, last updated 2026-10-19 09:00:00");
    assert_eq!(get("f2").next_action, "in_review, last updated 2026-10-19 08:00:00");
    assert_eq!(get("f3").next_action, "pushed, last updated 2026-10-19 07:00:00");
    assert_eq!(get("f4").next_action, "ci_issues, last updated 2026-10-19 06:00:00");
    assert_eq!(get("f5").next_action, "Blocked: waiting on review");
    assert_eq!(get("f6").next_action, "Not started");
    let posture = |id: &str| projects.projects.iter().find(|p| p.id == id).map(|p| p.posture.clone()).expect(id);
    assert_eq!((posture("p1").as_str(), posture("p2").as_str(), posture("p3").as_str(), posture("p4").as_str()), ("blocked", "watch", "nominal", "unknown"));
    assert_eq!(posture("p6"), "unknown", "an archived project with no open work is not nominal");
}

#[test]
fn posture_reflects_blocked_and_open_work() {
    let conn = flow_db("posture");
    let projects = list_projects(&conn).expect("projects");
    let posture = |id: &str| projects.projects.iter().find(|p| p.id == id).map(|p| p.posture.clone()).expect(id);
    assert_eq!(posture("p1"), "blocked", "a blocked work order must show");
    assert_eq!(posture("p2"), "watch", "open work and nothing blocked");
    assert_eq!(posture("p3"), "nominal", "no open work");
    assert_eq!(posture("p4"), "unknown", "posture is only assessed for active projects");
    assert_eq!(posture("p6"), "unknown", "an archived project with no open work is not nominal");
}

#[test]
fn only_the_fifty_most_recent_closed_work_orders_are_listed() {
    let conn = flow_db("closedcap");
    for i in 0..60 {
        conn.execute(
            "INSERT INTO business_work_orders VALUES (?1, 'p1', 'm1', 'Closed', 'closed', 'infrastructure', NULL, NULL, ?2, '2026-09-01')",
            rusqlite::params![format!("closed{i}"), format!("2026-08-01 {:02}:{:02}:00", i / 60, i % 60)],
        )
        .expect("seed closed");
    }
    let wos = list_work_orders(&conn).expect("work orders");
    let closed: Vec<&str> = wos.work_orders.iter().filter(|w| w.state == "approved_placeholder").map(|w| w.id.as_str()).collect();
    assert_eq!(closed.len(), 50, "exactly the cap: {}", closed.len());
    assert!(closed.contains(&"closed59"), "the newest is kept");
    assert!(!closed.contains(&"closed0") && !closed.contains(&"closed9"), "the oldest ten are dropped");
}

#[test]
fn timestamps_fall_back_through_last_updated_at_then_created_at() {
    let conn = flow_db("tsorder");
    conn.execute_batch(
        "DELETE FROM business_work_orders;
         INSERT INTO business_work_orders VALUES ('c_none','p1','m1','No stamps','created','infrastructure',NULL,NULL,NULL,NULL);
         INSERT INTO business_work_orders VALUES ('b_created','p1','m1','Created only','created','infrastructure',NULL,NULL,NULL,'2026-10-01 00:00:00');
         INSERT INTO business_work_orders VALUES ('a_last','p1','m1','Last updated','created','infrastructure',NULL,NULL,'2026-10-10 00:00:00','2026-09-01 00:00:00');",
    )
    .expect("seed");
    let ids: Vec<String> = list_work_orders(&conn).expect("work orders").work_orders.into_iter().map(|w| w.id).collect();
    assert_eq!(ids, vec!["a_last", "b_created", "c_none"]);
}

#[test]
fn blocked_work_orders_are_not_reported_as_approvals() {
    // Dream Studio records no approval requests; a blocked work order is blocked, not awaiting approval.
    let conn = flow_db("noapprovals");
    assert!(list_approvals(&conn).expect("approvals").approvals.is_empty());
    let wos = list_work_orders(&conn).expect("work orders");
    let blocked = wos.work_orders.iter().find(|w| w.id == "f5").expect("the blocked work order is still listed");
    assert_eq!(blocked.state, "blocked");
}

#[test]
fn a_row_that_fails_to_decode_is_an_error_not_a_missing_row() {
    let path = std::env::temp_dir().join(format!("dream-command-baddecode-{}.db", std::process::id()));
    let _ = std::fs::remove_file(&path);
    let conn = Connection::open(&path).expect("create temp db");
    conn.execute_batch(
        "CREATE TABLE business_projects (project_id TEXT, name BLOB, description TEXT, status TEXT, updated_at TEXT);
         CREATE TABLE business_milestones (milestone_id TEXT, project_id TEXT, title TEXT, status TEXT, created_at TEXT, order_index INTEGER);
         CREATE TABLE business_work_orders (work_order_id TEXT, project_id TEXT, milestone_id TEXT, title TEXT, status TEXT,
                                            work_order_type TEXT, block_reason TEXT, updated_at TEXT, last_updated_at TEXT, created_at TEXT);
         INSERT INTO business_projects VALUES ('p1', X'00FF', '', 'active', '2026-10-19 10:00:00');",
    )
    .expect("seed");
    assert!(list_projects(&conn).is_err(), "an undecodable row must surface, not vanish");
}

#[test]
fn freshness_boundaries_are_pinned_on_both_sides() {
    let now = 1_792_411_200;
    let at = |secs_ago: i64| freshness_state_at(&iso_utc(now - secs_ago), now);
    assert_eq!(at(7 * 86_400), "fresh");
    assert_eq!(at(7 * 86_400 + 1), "watch");
    assert_eq!(at(30 * 86_400), "watch");
    assert_eq!(at(30 * 86_400 + 1), "stale");
}

#[test]
fn freshness_signals_age_the_handoff_and_never_call_a_count_fresh() {
    let now = 1_792_411_200;
    let build = |handoff: Option<i64>| {
        let conn = Connection::open_in_memory().expect("memory db");
        conn.execute_batch(
            "CREATE TABLE raw_handoffs (id INTEGER PRIMARY KEY, project_id TEXT, topic TEXT, next_action TEXT, created_at TEXT);
             CREATE TABLE reg_gotchas (gotcha_id INTEGER);
             INSERT INTO reg_gotchas VALUES (1),(2),(3);",
        )
        .expect("schema");
        if let Some(secs_ago) = handoff {
            conn.execute(
                "INSERT INTO raw_handoffs (project_id, topic, next_action, created_at) VALUES ('p', 't', '', ?1)",
                rusqlite::params![iso_utc(now - secs_ago)],
            )
            .expect("seed handoff");
        }
        list_freshness(&conn, now).expect("freshness")
    };
    let state = |r: &dream_command_lib::commands::intelligence::FreshnessResponse, id: &str| {
        r.freshness.iter().find(|s| s.id == id).map(|s| s.state.clone())
    };

    assert_eq!(state(&build(Some(3_600)), "last-handoff:p").as_deref(), Some("fresh"));
    assert_eq!(state(&build(Some(60 * 86_400)), "last-handoff:p").as_deref(), Some("stale"));
    assert_eq!(state(&build(None), "last-handoff:p"), None, "no handoff, no signal");
    let counted = build(None);
    let gotchas = counted.freshness.iter().find(|s| s.id == "gotcha-count").expect("gotcha count");
    assert_eq!(gotchas.state, "unknown", "a row count has no age, so it cannot be fresh");
    assert!(gotchas.label.contains('3'), "{}", gotchas.label);
}

#[test]
fn evidence_lists_exactly_the_three_newest_per_project_newest_first() {
    let path = std::env::temp_dir().join(format!("dream-command-evidence3-{}.db", std::process::id()));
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
    let topics: Vec<String> = list_evidence(&conn)
        .expect("evidence")
        .evidence
        .into_iter()
        .filter(|e| e.project_id == "busy")
        .map(|e| e.title)
        .collect();
    assert_eq!(topics, vec!["busy 11", "busy 10", "busy 9"]);
}

#[test]
fn status_reports_read_only_authority_and_unknown_adapter_state() {
    let conn = Connection::open_in_memory().expect("memory db");
    conn.execute_batch(
        "CREATE TABLE adapter_authority_profiles (adapter_id TEXT, adapter_type TEXT, adapter_name TEXT, authority_role TEXT);
         INSERT INTO adapter_authority_profiles VALUES ('a1','claude','Claude Code','projection');
         INSERT INTO adapter_authority_profiles VALUES ('a2','legacy','Old Thing','role-disabled-x');",
    )
    .expect("seed");
    let status = build_status(&conn, 1_792_411_200).expect("status");

    assert_eq!(status.authority.mode, "read_only");
    assert_eq!(status.authority.canonical_source, "Dream Studio");
    assert_eq!(status.operator.data_mode, "tauri");
    assert_eq!(status.generated_at, "2026-10-19T12:00:00Z");
    let state = |id: &str| status.adapters.iter().find(|a| a.id == id).map(|a| a.state.clone()).expect(id);
    assert_eq!(state("a1"), "unknown");
    assert_eq!(state("a2"), "offline", "a role that contains disabled, not only one equal to it");
}

#[test]
fn contract_atlas_states_and_edges_come_from_each_adapters_role() {
    let conn = Connection::open_in_memory().expect("memory db");
    conn.execute_batch(
        "CREATE TABLE adapter_authority_profiles (adapter_id TEXT, adapter_type TEXT, adapter_name TEXT, authority_role TEXT);
         INSERT INTO adapter_authority_profiles VALUES ('a1','claude','Claude Code','projection');
         INSERT INTO adapter_authority_profiles VALUES ('a2','codex','Codex','executor');",
    )
    .expect("seed");
    let atlas = build_contract_atlas(&conn).expect("atlas");
    let node = |id: &str| atlas.nodes.iter().find(|n| n.id == id).map(|n| (n.kind.clone(), n.state.clone())).expect(id);
    let label = |id: &str| atlas.nodes.iter().find(|n| n.id == id).map(|n| n.label.clone()).expect(id);
    assert_eq!((label("a1").as_str(), label("a2").as_str()), ("Claude Code", "Codex"));
    assert_eq!(node("a1"), ("adapter".to_string(), "projected".to_string()));
    assert_eq!(node("a2"), ("adapter".to_string(), "placeholder".to_string()), "only a projection role is a projected adapter");
    let edge = |to: &str| atlas.edges.iter().find(|e| e.from == "dream-studio" && e.to == to).map(|e| e.label.clone()).expect(to);
    assert_eq!(edge("a1"), "projection");
    assert_eq!(edge("a2"), "executor");
    assert!(atlas.nodes.iter().any(|n| n.id == "dream-studio" && n.state == "canonical"));
}



#[test]
fn capabilities_are_an_explicit_placeholder_and_never_read_an_assumed_skills_table() {
    // Dream Studio dropped its skills table; reading one that happens to exist would be guessing its schema.
    let conn = real_schema_db("nocaps2");
    conn.execute_batch(
        "CREATE TABLE reg_skills (skill_id TEXT, pack TEXT, mode TEXT, description TEXT);
         INSERT INTO reg_skills VALUES ('s1','ds-core','think','Think it through');",
    )
    .expect("seed");
    let caps = list_capabilities(&conn).expect("capabilities").capabilities;
    let skills = caps.iter().find(|c| c.id == "skills-registry").expect("the skills registry is listed");
    assert_eq!(skills.status, "placeholder", "a skills table that is there is still not read");
}

#[test]
fn reads_a_wal_database_while_a_writer_is_mid_transaction() {
    use std::time::{Duration, Instant};
    // The real Dream Studio database is in WAL mode: a reader must see the last committed state
    // immediately while another connection holds an open write transaction.
    let path = std::env::temp_dir().join(format!("dream-command-wal-{}.db", std::process::id()));
    for ext in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{}", path.display(), ext));
    }
    let writer = Connection::open(&path).expect("writer");
    writer.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE t (x INTEGER); INSERT INTO t VALUES (1);").expect("seed");
    writer.execute_batch("BEGIN; INSERT INTO t VALUES (2);").expect("hold an open write transaction");

    let started = Instant::now();
    let conn = open_db_at(&path).expect("open read-only");
    let count: i64 = conn.query_row("SELECT COUNT(*) FROM t", [], |r| r.get(0)).expect("read");
    let journal: String = conn.query_row("PRAGMA journal_mode", [], |row| row.get(0)).expect("journal mode");
    assert_eq!(journal, "wal", "this test is about a WAL database");
    assert_eq!(count, 1, "only committed rows are visible");
    assert!(started.elapsed() < Duration::from_secs(2), "a WAL reader must not wait for the writer");
    assert!(conn.execute("INSERT INTO t VALUES (3)", []).is_err(), "and it is still read-only");
    writer.execute_batch("ROLLBACK;").expect("release");
}

#[test]
fn mixed_timestamp_formats_sort_by_instant_not_by_text() {
    let conn = flow_db("mixedts");
    conn.execute_batch(
        "DELETE FROM business_work_orders;
         INSERT INTO business_work_orders VALUES ('a_iso_early','p1','m1','A','created','infrastructure',NULL,NULL,'2026-10-19T09:00:00+00:00',NULL);
         INSERT INTO business_work_orders VALUES ('b_space_mid','p1','m1','B','created','infrastructure',NULL,NULL,'2026-10-19 10:00:00',NULL);
         INSERT INTO business_work_orders VALUES ('c_iso_late','p1','m1','C','created','infrastructure',NULL,NULL,'2026-10-19T11:00:00+00:00',NULL);",
    )
    .expect("seed");
    let ids: Vec<String> = list_work_orders(&conn).expect("work orders").work_orders.into_iter().map(|w| w.id).collect();
    assert_eq!(ids, vec!["c_iso_late", "b_space_mid", "a_iso_early"], "text order would put the space format last");

    // The same holds for the closed-work cap: the 50 newest by instant survive, whatever text format they use.
    for i in 0..60 {
        let stamp = if i % 2 == 0 {
            format!("2026-08-01 {:02}:{:02}:00", i / 60, i % 60)
        } else {
            format!("2026-08-01T{:02}:{:02}:00+00:00", i / 60, i % 60)
        };
        conn.execute(
            "INSERT INTO business_work_orders VALUES (?1, 'p1', 'm1', 'Closed', 'closed', 'infrastructure', NULL, NULL, ?2, '2026-09-01')",
            rusqlite::params![format!("cm{i}"), stamp],
        )
        .expect("seed closed");
    }
    let kept: std::collections::HashSet<String> = list_work_orders(&conn)
        .expect("work orders")
        .work_orders
        .into_iter()
        .filter(|w| w.id.starts_with("cm"))
        .map(|w| w.id)
        .collect();
    let expected: std::collections::HashSet<String> = (10..60).map(|i| format!("cm{i}")).collect();
    assert_eq!(kept, expected, "the closed cap must order by instant too");
}

#[test]
fn projects_are_listed_newest_first() {
    let conn = flow_db("projorder");
    // Inserted last but the newest: ordering must come from the data, not from insertion order.
    conn.execute_batch("INSERT INTO business_projects VALUES ('p5','Newest','','active','2026-10-20 08:00:00');")
        .expect("seed");
    let ids: Vec<String> = list_projects(&conn).expect("projects").projects.into_iter().map(|p| p.id).collect();
    assert_eq!(ids, vec!["p5", "p1", "p2", "p3", "p4", "p6"]);
}

#[test]
fn closed_work_says_so() {
    let conn = flow_db("closedtext");
    conn.execute_batch(
        "INSERT INTO business_work_orders VALUES ('done','p1','m1','Done','closed','infrastructure',NULL,NULL,'2026-10-10 00:00:00',NULL);",
    )
    .expect("seed");
    let wos = list_work_orders(&conn).expect("work orders");
    let done = wos.work_orders.iter().find(|w| w.id == "done").expect("done");
    assert_eq!((done.state.as_str(), done.next_action.as_str()), ("approved_placeholder", "Closed"));
}

#[test]
fn row_decode_failures_surface_on_every_route() {
    let make = |schema: &str| {
        let conn = Connection::open_in_memory().expect("memory db");
        conn.execute_batch(schema).expect("schema");
        conn
    };
    let wo = make(
        "CREATE TABLE business_work_orders (work_order_id TEXT, project_id TEXT, milestone_id TEXT, title BLOB, status TEXT, work_order_type TEXT, block_reason TEXT, updated_at TEXT, last_updated_at TEXT, created_at TEXT);
         INSERT INTO business_work_orders VALUES ('w','p','m',X'00FF','created','t',NULL,NULL,'2026-10-19 00:00:00',NULL);",
    );
    assert!(list_work_orders(&wo).is_err(), "work orders must surface a decode failure");

    let ev = make(
        "CREATE TABLE raw_handoffs (id INTEGER PRIMARY KEY, project_id TEXT, topic BLOB, next_action TEXT, created_at TEXT);
         INSERT INTO raw_handoffs (project_id, topic, next_action, created_at) VALUES ('p', X'00FF', '', '2026-10-19 00:00:00');",
    );
    assert!(list_evidence(&ev).is_err(), "evidence must surface a decode failure");

    let atlas = make(
        "CREATE TABLE adapter_authority_profiles (adapter_id TEXT, adapter_type TEXT, adapter_name BLOB, authority_role TEXT);
         INSERT INTO adapter_authority_profiles VALUES ('a','t',X'00FF','projection');",
    );
    assert!(build_contract_atlas(&atlas).is_err(), "the atlas must surface a decode failure");

    let fresh = make("CREATE TABLE raw_handoffs (id INTEGER PRIMARY KEY, project_id TEXT, topic TEXT, next_action TEXT, created_at TEXT);");
    assert!(list_freshness(&fresh, 1_792_411_200).is_err(), "a missing gotcha table must surface, not vanish");
}

#[test]
fn freshness_uses_the_newest_handoff() {
    let now = 1_792_411_200;
    let conn = Connection::open_in_memory().expect("memory db");
    conn.execute_batch(
        "CREATE TABLE raw_handoffs (id INTEGER PRIMARY KEY, project_id TEXT, topic TEXT, next_action TEXT, created_at TEXT);
         CREATE TABLE reg_gotchas (gotcha_id INTEGER);",
    )
    .expect("schema");
    for secs_ago in [60 * 86_400, 3_600, 90 * 86_400] {
        conn.execute(
            "INSERT INTO raw_handoffs (project_id, topic, next_action, created_at) VALUES ('p','t','',?1)",
            rusqlite::params![iso_utc(now - secs_ago)],
        )
        .expect("seed");
    }
    let r = list_freshness(&conn, now).expect("freshness");
    let handoff = r.freshness.iter().find(|s| s.id == "last-handoff:p").expect("handoff signal");
    assert_eq!(handoff.state, "fresh", "the newest handoff decides, not the first or oldest row");
}

#[test]
fn timestamps_are_validated_and_round_trip_exactly() {
    for bad in ["2026-02-30 00:00:00", "2026-04-31 00:00:00", "2026-13-01 00:00:00", "2026-00-10 00:00:00", "2026-10-00 00:00:00", "2026-10-19 24:00:00", "2026-10-19 00:60:00"] {
        assert_eq!(parse_epoch_secs(bad), None, "{bad} is not a real timestamp");
    }
    let mut e: i64 = -2_000_000_000;
    while e < 4_100_000_000 {
        assert_eq!(parse_epoch_secs(&iso_utc(e)), Some(e), "round trip failed at {e} ({})", iso_utc(e));
        e += 86_400 * 37 + 3_601;
    }
    for e in [951_782_400i64, 951_868_800, 4_107_542_400, 1_704_067_200, 1_709_164_800] {
        assert_eq!(parse_epoch_secs(&iso_utc(e)), Some(e), "leap/Jan/Feb edge {}", iso_utc(e));
    }
    assert_eq!(parse_epoch_secs("2026-10-19T12:00:00.123456+00:00"), parse_epoch_secs("2026-10-19 12:00:00"), "suffixes are ignored");
}

#[test]
fn evidence_rows_carry_their_source_fields() {
    let conn = Connection::open_in_memory().expect("memory db");
    conn.execute_batch(
        "CREATE TABLE raw_handoffs (id INTEGER PRIMARY KEY, project_id TEXT, topic TEXT, next_action TEXT, created_at TEXT);
         INSERT INTO raw_handoffs (project_id, topic, next_action, created_at) VALUES ('proj', 'The topic', 'Do the thing', '2026-10-19 10:00:00');
         INSERT INTO raw_handoffs (project_id, topic, next_action, created_at) VALUES (NULL, NULL, NULL, '2026-10-18 10:00:00');",
    )
    .expect("seed");
    let evidence = list_evidence(&conn).expect("evidence").evidence;
    let first = &evidence[0];
    assert_eq!(
        (first.project_id.as_str(), first.title.as_str(), first.summary.as_str(), first.captured_at.as_str(), first.kind.as_str(), first.status.as_str()),
        ("proj", "The topic", "Do the thing", "2026-10-19 10:00:00", "handoff", "available")
    );
    let blank = &evidence[1];
    assert_eq!((blank.project_id.as_str(), blank.title.as_str()), ("", "Session handoff"));
}

#[test]
fn the_bridge_sets_its_own_ten_second_busy_timeout() {
    // rusqlite defaults to 5 s; the bridge deliberately waits longer for Dream Studio's writer.
    let conn = open_db_at(&temp_db("timeout")).expect("open");
    let waited_ms: i64 = conn.query_row("PRAGMA busy_timeout", [], |r| r.get(0)).expect("pragma");
    assert_eq!(waited_ms, 10_000);
}

#[test]
fn work_order_fields_come_from_the_right_columns() {
    let conn = flow_db("wofields");
    conn.execute_batch(
        "INSERT INTO business_work_orders VALUES ('x1','pX','mX','Distinct title','created','type-x',NULL,NULL,'2026-10-19 12:34:56','2026-09-09');",
    )
    .expect("seed");
    let wos = list_work_orders(&conn).expect("work orders");
    let x = wos.work_orders.iter().find(|w| w.id == "x1").expect("x1");
    assert_eq!(
        (x.title.as_str(), x.project_id.as_str(), x.milestone_id.as_str(), x.work_order_type.as_str(), x.updated_at.as_str()),
        ("Distinct title", "pX", "mX", "type-x", "2026-10-19 12:34:56")
    );
}

#[test]
fn project_fields_come_from_the_right_columns() {
    let conn = flow_db("projfields");
    let projects = list_projects(&conn).expect("projects");
    let p1 = projects.projects.iter().find(|p| p.id == "p1").expect("p1");
    assert_eq!(p1.name, "Flow");
    assert_eq!(p1.summary, "Flow summary");
    assert_eq!(p1.phase, "active");
    assert_eq!(p1.updated_at, "2026-10-19 10:00:00");
    let paused = projects.projects.iter().find(|p| p.id == "p4").expect("p4");
    assert_eq!(paused.phase, "paused", "phase is the project's own status, not a constant");
}

#[test]
fn adapter_fields_come_from_the_right_columns_and_decode_errors_surface() {
    let conn = Connection::open_in_memory().expect("memory db");
    conn.execute_batch(
        "CREATE TABLE adapter_authority_profiles (adapter_id TEXT, adapter_type TEXT, adapter_name TEXT, authority_role TEXT);
         INSERT INTO adapter_authority_profiles VALUES ('id-1','type-1','Name One','role-one');",
    )
    .expect("seed");
    let status = build_status(&conn, 1_792_411_200).expect("status");
    let a = &status.adapters[0];
    assert_eq!((a.id.as_str(), a.name.as_str(), a.scope.as_str(), a.note.as_str()), ("id-1", "Name One", "type-1", "role-one"));

    let bad = Connection::open_in_memory().expect("memory db");
    bad.execute_batch(
        "CREATE TABLE adapter_authority_profiles (adapter_id TEXT, adapter_type TEXT, adapter_name BLOB, authority_role TEXT);
         INSERT INTO adapter_authority_profiles VALUES ('a','t',X'00FF','projection');",
    )
    .expect("seed");
    assert!(build_status(&bad, 1_792_411_200).is_err(), "adapter decode errors must surface");
}

#[test]
fn freshness_surfaces_a_missing_handoff_table_and_carries_the_handoff_timestamp_as_its_age() {
    let no_handoffs = Connection::open_in_memory().expect("memory db");
    no_handoffs.execute_batch("CREATE TABLE reg_gotchas (gotcha_id INTEGER);").expect("schema");
    assert!(list_freshness(&no_handoffs, 1_792_411_200).is_err(), "a missing raw_handoffs table is an error, not no signal");

    let conn = Connection::open_in_memory().expect("memory db");
    conn.execute_batch(
        "CREATE TABLE raw_handoffs (id INTEGER PRIMARY KEY, project_id TEXT, topic TEXT, next_action TEXT, created_at TEXT);
         CREATE TABLE reg_gotchas (gotcha_id INTEGER);
         INSERT INTO raw_handoffs (project_id, topic, next_action, created_at) VALUES ('p','t','','2026-10-19 11:00:00');",
    )
    .expect("schema");
    let r = list_freshness(&conn, 1_792_411_200).expect("freshness");
    let handoff = r.freshness.iter().find(|s| s.id == "last-handoff:p").expect("handoff");
    assert_eq!(handoff.age, "2026-10-19 11:00:00", "the age field shows when it happened");
    assert_eq!((handoff.source.as_str(), handoff.label.as_str()), ("raw_handoffs", "Last session handoff"));
}

#[test]
fn now_is_the_real_clock() {
    let real = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).expect("clock").as_secs() as i64;
    assert!((now_epoch_secs() - real).abs() <= 5, "now_epoch_secs must be the wall clock");
}

#[test]
fn the_command_wrappers_read_the_home_database_and_use_the_current_time() {
    // The commands open the database under the home directory and stamp it with the current time.
    // Everything here runs in one test because it sets the process environment.
    let home = std::env::temp_dir().join(format!("dream-command-home-{}", std::process::id()));
    let state = home.join(".dream-studio").join("state");
    std::fs::create_dir_all(&state).expect("home dirs");
    let db = state.join("studio.db");
    let _ = std::fs::remove_file(&db);
    let conn = Connection::open(&db).expect("create home db");
    let forty_days_ago = iso_utc(now_epoch_secs() - 40 * 86_400);
    conn.execute_batch(&format!(
        "CREATE TABLE raw_handoffs (id INTEGER PRIMARY KEY, project_id TEXT, topic TEXT, next_action TEXT, created_at TEXT);
         CREATE TABLE reg_gotchas (gotcha_id INTEGER);
         CREATE TABLE adapter_authority_profiles (adapter_id TEXT, adapter_type TEXT, adapter_name TEXT, authority_role TEXT);
         INSERT INTO adapter_authority_profiles VALUES ('a','t','Adapter','projection');
         INSERT INTO raw_handoffs (project_id, topic, next_action, created_at) VALUES ('p','t','','{forty_days_ago}');"
    ))
    .expect("seed");
    drop(conn);
    std::env::set_var("USERPROFILE", &home);
    std::env::set_var("HOME", &home);

    let fresh = tauri::async_runtime::block_on(get_freshness()).expect("freshness through the wrapper");
    let handoff = fresh.freshness.iter().find(|s| s.id == "last-handoff:p").expect("handoff");
    assert_eq!(handoff.state, "stale", "a 40 day old handoff is stale against the real clock");

    let status = tauri::async_runtime::block_on(get_status()).expect("status through the wrapper");
    let stamped = parse_epoch_secs(&status.generated_at).expect("generated_at parses");
    assert!((stamped - now_epoch_secs()).abs() <= 5, "generated_at is now: {}", status.generated_at);
    let conn = dream_command_lib::commands::db::open_db().expect("open_db resolves the home database");
    assert!(conn.execute("CREATE TABLE zz (x INTEGER)", []).is_err(), "open_db must be read-only");
}

#[test]
fn timestamp_precedence_is_last_updated_then_updated_then_created() {
    let conn = flow_db("tsprecedence");
    conn.execute_batch(
        "DELETE FROM business_work_orders;
         INSERT INTO business_work_orders VALUES ('only_updated','p1','m1','U','created','t',NULL,'2026-10-10 00:00:00',NULL,'2026-09-01 00:00:00');
         INSERT INTO business_work_orders VALUES ('both_set','p1','m1','B','created','t',NULL,'2026-10-20 00:00:00','2026-10-12 00:00:00','2026-09-01 00:00:00');
         INSERT INTO business_work_orders VALUES ('only_created','p1','m1','C','created','t',NULL,NULL,NULL,'2026-10-05 00:00:00');",
    )
    .expect("seed");
    let wos = list_work_orders(&conn).expect("work orders").work_orders;
    let shown: Vec<(&str, &str)> = wos.iter().map(|w| (w.id.as_str(), w.updated_at.as_str())).collect();
    assert_eq!(
        shown,
        vec![
            ("both_set", "2026-10-12 00:00:00"),      // last_updated_at wins over a newer updated_at
            ("only_updated", "2026-10-10 00:00:00"),  // updated_at is used when last_updated_at is NULL
            ("only_created", "2026-10-05 00:00:00"),  // created_at is the last resort
        ]
    );
}

#[test]
fn the_closed_cap_orders_by_updated_at_when_last_updated_is_null() {
    let conn = flow_db("closedcap2");
    for i in 0..60 {
        conn.execute(
            "INSERT INTO business_work_orders VALUES (?1, 'p1', 'm1', 'Closed', 'closed', 'infrastructure', NULL, ?2, NULL, '2026-09-01 00:00:00')",
            rusqlite::params![format!("uc{i}"), format!("2026-08-01 {:02}:{:02}:00", i / 60, i % 60)],
        )
        .expect("seed closed");
    }
    let wos = list_work_orders(&conn).expect("work orders");
    let kept: Vec<&str> = wos.work_orders.iter().filter(|w| w.id.starts_with("uc")).map(|w| w.id.as_str()).collect();
    assert_eq!(kept.len(), 50);
    assert!(kept.contains(&"uc59") && !kept.contains(&"uc0"), "the cap keeps the newest by updated_at, not by created_at");
}

#[test]
fn handoff_freshness_is_reported_per_project() {
    let now = 1_792_411_200;
    let conn = Connection::open_in_memory().expect("memory db");
    conn.execute_batch(
        "CREATE TABLE raw_handoffs (id INTEGER PRIMARY KEY, project_id TEXT, topic TEXT, next_action TEXT, created_at TEXT);
         CREATE TABLE reg_gotchas (gotcha_id INTEGER);",
    )
    .expect("schema");
    for (project, secs_ago) in [("busy", 3_600), ("busy", 90 * 86_400), ("quiet", 60 * 86_400)] {
        conn.execute(
            "INSERT INTO raw_handoffs (project_id, topic, next_action, created_at) VALUES (?1, 't', '', ?2)",
            rusqlite::params![project, iso_utc(now - secs_ago)],
        )
        .expect("seed");
    }
    conn.execute("INSERT INTO raw_handoffs (project_id, topic, next_action, created_at) VALUES (NULL, 't', '', ?1)", rusqlite::params![iso_utc(now - 3_600)])
        .expect("seed null project");

    let r = list_freshness(&conn, now).expect("freshness");
    let by_project = |p: &str| r.freshness.iter().find(|s| s.id.starts_with("last-handoff") && s.project_id == p).map(|s| s.state.clone());
    assert_eq!(by_project("busy").as_deref(), Some("fresh"), "each project's newest handoff, not the global newest");
    assert_eq!(by_project("quiet").as_deref(), Some("stale"), "a quiet project is not freshened by another project's handoff");
    assert_eq!(by_project(""), None, "a handoff with no project belongs to no room");
    let assigned = r.freshness.iter().find(|s| s.project_id == "busy").expect("busy");
    assert_eq!(assigned.label, "Last session handoff");
    assert_eq!(by_project("nobody"), None, "no handoff, no signal");
    let counts = r.freshness.iter().filter(|s| s.id.starts_with("last-handoff")).count();
    assert_eq!(counts, 2);
    let gotchas = r.freshness.iter().find(|s| s.id == "gotcha-count").expect("gotchas");
    assert_eq!(gotchas.project_id, "*", "the gotcha count is global, marked as such");
}

#[test]
fn the_closed_cap_orders_mixed_timestamp_formats_by_instant() {
    let conn = flow_db("closedmixed");
    for i in 0..60 {
        let stamp = if i % 2 == 0 {
            format!("2026-08-01 {:02}:{:02}:00", i / 60, i % 60)
        } else {
            format!("2026-08-01T{:02}:{:02}:00+00:00", i / 60, i % 60)
        };
        conn.execute(
            "INSERT INTO business_work_orders VALUES (?1, 'p1', 'm1', 'Closed', 'closed', 'infrastructure', NULL, NULL, ?2, '2026-09-01')",
            rusqlite::params![format!("mc{i}"), stamp],
        )
        .expect("seed closed");
    }
    let wos = list_work_orders(&conn).expect("work orders");
    let kept: std::collections::HashSet<String> =
        wos.work_orders.iter().filter(|w| w.id.starts_with("mc")).map(|w| w.id.clone()).collect();
    let expected: std::collections::HashSet<String> = (10..60).map(|i| format!("mc{i}")).collect();
    assert_eq!(kept, expected, "the 50 newest by instant survive, whatever text format they use");
}

#[test]
fn a_work_order_with_every_nullable_column_null_still_lists() {
    let conn = flow_db("allnull");
    conn.execute_batch(
        "INSERT INTO business_work_orders VALUES ('n1', NULL, NULL, NULL, 'created', NULL, NULL, NULL, '2026-10-19 12:00:00', NULL);
         INSERT INTO business_work_orders VALUES ('n2', NULL, NULL, NULL, 'closed', NULL, NULL, NULL, '2026-10-19 11:00:00', NULL);",
    )
    .expect("seed");
    let wos = list_work_orders(&conn).expect("NULL project, milestone, title and type must not fail the route");
    let n = wos.work_orders.iter().find(|w| w.id == "n1").expect("n1");
    assert_eq!(
        (n.project_id.as_str(), n.milestone_id.as_str(), n.title.as_str(), n.work_order_type.as_str()),
        ("", "", "(untitled)", "")
    );
    let closed = wos.work_orders.iter().find(|w| w.id == "n2").expect("closed rows with NULL columns list too");
    assert_eq!(
        (closed.project_id.as_str(), closed.milestone_id.as_str(), closed.title.as_str(), closed.work_order_type.as_str()),
        ("", "", "(untitled)", "")
    );
}

#[test]
fn unassigned_handoffs_produce_no_signal() {
    let now = 1_792_411_200;
    let conn = Connection::open_in_memory().expect("memory db");
    conn.execute_batch(
        "CREATE TABLE raw_handoffs (id INTEGER PRIMARY KEY, project_id TEXT, topic TEXT, next_action TEXT, created_at TEXT);
         CREATE TABLE reg_gotchas (gotcha_id INTEGER);",
    )
    .expect("schema");
    conn.execute(
        "INSERT INTO raw_handoffs (project_id, topic, next_action, created_at) VALUES (NULL, 't', '', ?1)",
        rusqlite::params![iso_utc(now - 3_600)],
    )
    .expect("seed");
    conn.execute(
        "INSERT INTO raw_handoffs (project_id, topic, next_action, created_at) VALUES ('', 't', '', ?1)",
        rusqlite::params![iso_utc(now - 3_600)],
    )
    .expect("seed empty project");
    let r = list_freshness(&conn, now).expect("freshness");
    assert!(
        !r.freshness.iter().any(|s| s.id.starts_with("last-handoff")),
        "a handoff with no project must not become a signal any room could show"
    );
    assert!(r.freshness.iter().any(|s| s.id == "gotcha-count" && s.project_id == "*"), "the global count remains");
}

#[test]
fn freshness_surfaces_a_handoff_timestamp_that_cannot_be_decoded() {
    let conn = Connection::open_in_memory().expect("memory db");
    conn.execute_batch(
        "CREATE TABLE raw_handoffs (id INTEGER PRIMARY KEY, project_id TEXT, topic TEXT, next_action TEXT, created_at BLOB);
         CREATE TABLE reg_gotchas (gotcha_id INTEGER);
         INSERT INTO raw_handoffs (project_id, topic, next_action, created_at) VALUES ('p', 't', '', X'00FF');",
    )
    .expect("seed");
    assert!(list_freshness(&conn, 1_792_411_200).is_err(), "an undecodable timestamp must surface, not drop the signal");
}

#[test]
fn evidence_orders_mixed_timestamp_formats_by_instant() {
    let conn = Connection::open_in_memory().expect("memory db");
    conn.execute_batch(
        "CREATE TABLE raw_handoffs (id INTEGER PRIMARY KEY, project_id TEXT, topic TEXT, next_action TEXT, created_at TEXT);
         INSERT INTO raw_handoffs (project_id, topic, next_action, created_at) VALUES ('p', 'e0', '', '2026-10-19T09:00:00+00:00');
         INSERT INTO raw_handoffs (project_id, topic, next_action, created_at) VALUES ('p', 'e1', '', '2026-10-19 10:00:00');
         INSERT INTO raw_handoffs (project_id, topic, next_action, created_at) VALUES ('p', 'e2', '', '2026-10-19T11:00:00+00:00');
         INSERT INTO raw_handoffs (project_id, topic, next_action, created_at) VALUES ('p', 'e3', '', '2026-10-19 12:00:00');
         INSERT INTO raw_handoffs (project_id, topic, next_action, created_at) VALUES ('p', 'e4', '', '2026-10-19T13:00:00+00:00');",
    )
    .expect("seed");
    let titles: Vec<String> = list_evidence(&conn).expect("evidence").evidence.into_iter().map(|e| e.title).collect();
    assert_eq!(titles, vec!["e4", "e3", "e2"], "the three newest by instant, newest first, across both text formats");
}

#[test]
fn evidence_returns_at_most_two_hundred_rows_and_three_per_project() {
    let conn = Connection::open_in_memory().expect("memory db");
    conn.execute_batch(
        "CREATE TABLE raw_handoffs (id INTEGER PRIMARY KEY, project_id TEXT, topic TEXT, next_action TEXT, created_at TEXT);",
    )
    .expect("schema");
    // 80 projects x 4 handoffs = 320 rows; three per project is 240 candidates, capped at 200.
    for project in 0..80 {
        for n in 0..4 {
            conn.execute(
                "INSERT INTO raw_handoffs (project_id, topic, next_action, created_at) VALUES (?1, ?2, '', ?3)",
                rusqlite::params![format!("proj{project:02}"), format!("t{n}"), format!("2026-10-{:02} 10:{:02}:00", 1 + (project % 28), n)],
            )
            .expect("seed");
        }
    }
    let evidence = list_evidence(&conn).expect("evidence").evidence;
    assert_eq!(evidence.len(), 200, "the cap is 200 rows");
    let per_project = |p: &str| evidence.iter().filter(|e| e.project_id == p).count();
    assert!(evidence.iter().all(|e| per_project(&e.project_id) <= 3), "never more than three per project");
    let ids: std::collections::HashSet<&str> = evidence.iter().map(|e| e.id.as_str()).collect();
    assert_eq!(ids.len(), 200, "every evidence id is distinct, not a constant");
}

#[test]
fn the_atlas_root_and_operator_surface_are_fixed_points_of_the_model() {
    let conn = Connection::open_in_memory().expect("memory db");
    conn.execute_batch("CREATE TABLE adapter_authority_profiles (adapter_id TEXT, adapter_type TEXT, adapter_name TEXT, authority_role TEXT);")
        .expect("schema");
    let atlas = build_contract_atlas(&conn).expect("atlas");
    let node = |id: &str| atlas.nodes.iter().find(|n| n.id == id).map(|n| (n.label.clone(), n.kind.clone(), n.state.clone())).expect(id);
    assert_eq!(node("dream-studio"), ("Dream Studio".to_string(), "authority".to_string(), "canonical".to_string()));
    assert_eq!(node("dream-command"), ("Dream Command".to_string(), "operator_surface".to_string(), "projected".to_string()));
    let root = atlas.edges.iter().find(|e| e.from == "dream-studio" && e.to == "dream-command").expect("root edge");
    assert_eq!(root.label, "projects to");
}

#[test]
fn a_blocked_work_order_with_no_reason_says_so_and_invents_nothing() {
    let conn = flow_db("noreason");
    conn.execute_batch(
        "INSERT INTO business_work_orders VALUES ('b1','p1','m1','No reason','blocked','infrastructure',NULL,NULL,'2026-10-19 12:00:00',NULL);
         INSERT INTO business_work_orders VALUES ('b2','p1','m1','Blank reason','blocked','infrastructure','   ',NULL,'2026-10-19 12:01:00',NULL);",
    )
    .expect("seed");
    let wos = list_work_orders(&conn).expect("work orders");
    for id in ["b1", "b2"] {
        let w = wos.work_orders.iter().find(|w| w.id == id).expect(id);
        assert_eq!(w.next_action, "Blocked, no reason recorded");
    }
}

#[test]
fn null_columns_become_empty_text_never_invented_text() {
    let conn = flow_db("nulldefaults");
    conn.execute_batch(
        "INSERT INTO business_projects VALUES ('pn','NullProject',NULL,'active',NULL);
         CREATE TABLE raw_handoffs (id INTEGER PRIMARY KEY, project_id TEXT, topic TEXT, next_action TEXT, created_at TEXT);
         INSERT INTO raw_handoffs (project_id, topic, next_action, created_at) VALUES ('pn', NULL, NULL, NULL);",
    )
    .expect("seed");
    let projects = list_projects(&conn).expect("projects");
    let p = projects.projects.iter().find(|p| p.id == "pn").expect("pn");
    assert_eq!((p.room.as_str(), p.summary.as_str(), p.updated_at.as_str()), ("", "", ""));

    let evidence = list_evidence(&conn).expect("evidence").evidence;
    let e = evidence.iter().find(|e| e.project_id == "pn").expect("handoff with NULLs");
    assert_eq!((e.title.as_str(), e.summary.as_str(), e.captured_at.as_str()), ("Session handoff", "", ""));
}

#[test]
fn a_malformed_timestamp_with_a_multibyte_character_never_panics() {
    // The 19th byte falls inside a multi-byte character: slicing there would panic inside a command.
    assert_eq!(parse_epoch_secs("2026-10-19 10:00:0é"), None);
    assert_eq!(parse_epoch_secs("2026-10-19 10:00:é0"), None);
    assert_eq!(freshness_state_at("日本語日本語日本語日本語日本語日本語日本語", 1_792_411_200), "unknown");
}

#[test]
fn the_newest_handoff_per_project_is_chosen_by_instant_across_text_formats() {
    let now = 1_792_411_200; // 2026-10-19T12:00:00Z
    let conn = Connection::open_in_memory().expect("memory db");
    conn.execute_batch(
        "CREATE TABLE raw_handoffs (id INTEGER PRIMARY KEY, project_id TEXT, topic TEXT, next_action TEXT, created_at TEXT);
         CREATE TABLE reg_gotchas (gotcha_id INTEGER);
         INSERT INTO raw_handoffs (project_id, topic, next_action, created_at) VALUES ('p', 'earlier iso', '', '2026-10-19T09:00:00+00:00');
         INSERT INTO raw_handoffs (project_id, topic, next_action, created_at) VALUES ('p', 'later space', '', '2026-10-19 10:00:00');",
    )
    .expect("seed");
    let r = list_freshness(&conn, now).expect("freshness");
    let handoff = r.freshness.iter().find(|s| s.id == "last-handoff:p").expect("handoff");
    assert_eq!(handoff.age, "2026-10-19 10:00:00", "text order would pick the ISO row because T sorts after a space");
}

#[test]
fn blocked_posture_depends_on_blocked_work_only() {
    let conn = flow_db("blockedonly");
    conn.execute_batch(
        "DELETE FROM business_projects; DELETE FROM business_work_orders;
         INSERT INTO business_projects VALUES ('only_blocked','OnlyBlocked','','active','2026-10-19 10:00:00');
         INSERT INTO business_projects VALUES ('only_review','OnlyReview','','active','2026-10-18 10:00:00');
         INSERT INTO business_work_orders VALUES ('x1','only_blocked','m1','B','blocked','t','why',NULL,'2026-10-19 09:00:00',NULL);
         INSERT INTO business_work_orders VALUES ('x2','only_review','m1','R','in_review','t',NULL,NULL,'2026-10-19 09:00:00',NULL);",
    )
    .expect("seed");
    let projects = list_projects(&conn).expect("projects");
    let posture = |id: &str| projects.projects.iter().find(|p| p.id == id).map(|p| p.posture.clone()).expect(id);
    assert_eq!(posture("only_blocked"), "blocked", "a project whose only open work is blocked is blocked");
    assert_eq!(posture("only_review"), "watch", "in review is open work, not blocked work");
}

#[test]
fn projects_are_ordered_by_instant_across_timestamp_text_formats() {
    let conn = flow_db("projmixed");
    conn.execute_batch(
        "DELETE FROM business_projects;
         INSERT INTO business_projects VALUES ('iso_early','IsoEarly','','active','2026-10-19T09:00:00+00:00');
         INSERT INTO business_projects VALUES ('space_mid','SpaceMid','','active','2026-10-19 10:00:00');
         INSERT INTO business_projects VALUES ('iso_late','IsoLate','','active','2026-10-19T11:00:00+00:00');",
    )
    .expect("seed");
    let ids: Vec<String> = list_projects(&conn).expect("projects").projects.into_iter().map(|p| p.id).collect();
    assert_eq!(ids, vec!["iso_late", "space_mid", "iso_early"], "text order would put the space format last");
}

#[test]
fn only_a_projection_role_is_a_projected_adapter() {
    let conn = Connection::open_in_memory().expect("memory db");
    conn.execute_batch(
        "CREATE TABLE adapter_authority_profiles (adapter_id TEXT, adapter_type TEXT, adapter_name TEXT, authority_role TEXT);
         INSERT INTO adapter_authority_profiles VALUES ('r1','t','Projection','projection');
         INSERT INTO adapter_authority_profiles VALUES ('r2','t','Executor','executor');
         INSERT INTO adapter_authority_profiles VALUES ('r3','t','Reviewer','reviewer');
         INSERT INTO adapter_authority_profiles VALUES ('r4','t','Observer','observer');
         INSERT INTO adapter_authority_profiles VALUES ('r5','t','Empty','');
         INSERT INTO adapter_authority_profiles VALUES ('r6','t','Lookalike','projection-extra');",
    )
    .expect("seed");
    let atlas = build_contract_atlas(&conn).expect("atlas");
    let state = |id: &str| atlas.nodes.iter().find(|n| n.id == id).map(|n| n.state.clone()).expect(id);
    assert_eq!(state("r1"), "projected");
    for id in ["r2", "r3", "r4", "r5", "r6"] {
        assert_eq!(state(id), "placeholder", "{id} is not a projection role");
    }
}
