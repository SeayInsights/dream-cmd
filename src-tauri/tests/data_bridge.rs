// The data bridge must open Dream Studio's SQLite read-only and be testable
// against a copy of the database, never the live file. This needs
// `open_db_at(&Path)` in commands::db and `commands` exported from the lib.

use dream_command_lib::commands::db::open_db_at;
use dream_command_lib::commands::intelligence::{
    build_contract_atlas, freshness_state_at, list_capabilities, list_evidence, list_freshness,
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
         INSERT INTO business_projects VALUES ('p1','Flow','','active','2026-10-19 10:00:00');
         INSERT INTO business_projects VALUES ('p2','QuietOpen','','active','2026-10-18 10:00:00');
         INSERT INTO business_projects VALUES ('p3','Idle','','active','2026-10-17 10:00:00');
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
    assert_eq!((get("f1").state.as_str(), get("f1").next_action.as_str()), ("draft", "Continue work order execution"));
    assert_eq!((get("f2").state.as_str(), get("f2").next_action.as_str()), ("ready_for_review", "Wait for the review lanes"));
    assert_eq!((get("f3").state.as_str(), get("f3").next_action.as_str()), ("ready_for_review", "Wait for CI on the pushed work"));
    assert_eq!((get("f4").state.as_str(), get("f4").next_action.as_str()), ("ready_for_review", "Fix the failing CI run"));
    assert_eq!((get("f5").state.as_str(), get("f5").next_action.as_str()), ("blocked", "Resolve: waiting on review"));
    assert_eq!(get("f6").next_action, "Run ds work-order start f6");
}

#[test]
fn posture_reflects_blocked_and_open_work() {
    let conn = flow_db("posture");
    let projects = list_projects(&conn).expect("projects");
    let posture = |id: &str| projects.projects.iter().find(|p| p.id == id).map(|p| p.posture.clone()).expect(id);
    assert_eq!(posture("p1"), "blocked", "a blocked work order must show");
    assert_eq!(posture("p2"), "watch", "open work and nothing blocked");
    assert_eq!(posture("p3"), "nominal", "no open work");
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

    assert_eq!(state(&build(Some(3_600)), "last-handoff").as_deref(), Some("fresh"));
    assert_eq!(state(&build(Some(60 * 86_400)), "last-handoff").as_deref(), Some("stale"));
    assert_eq!(state(&build(None), "last-handoff"), None, "no handoff, no signal");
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
fn capabilities_are_ordered_by_pack_then_mode_and_framed_by_pack() {
    let conn = real_schema_db("capsorder");
    conn.execute_batch(
        "CREATE TABLE reg_skills (skill_id TEXT, pack TEXT, mode TEXT, description TEXT);
         INSERT INTO reg_skills VALUES ('s3','zz-unknown','x','');
         INSERT INTO reg_skills VALUES ('s2','ds-domains','build','');
         INSERT INTO reg_skills VALUES ('s1','ds-core','think','Think it through');",
    )
    .expect("seed");
    let caps = list_capabilities(&conn).expect("capabilities").capabilities;
    let names: Vec<(&str, &str)> = caps.iter().map(|c| (c.name.as_str(), c.frame.as_str())).collect();
    assert_eq!(
        names,
        vec![("ds-core:think", "Assist"), ("ds-domains:build", "Operate"), ("zz-unknown:x", "Observe")]
    );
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
fn contract_atlas_has_one_node_and_one_edge_per_adapter() {
    let conn = Connection::open_in_memory().expect("memory db");
    conn.execute_batch(
        "CREATE TABLE adapter_authority_profiles (adapter_id TEXT, adapter_type TEXT, adapter_name TEXT, authority_role TEXT);
         INSERT INTO adapter_authority_profiles VALUES ('a1','claude','Claude Code','projection');
         INSERT INTO adapter_authority_profiles VALUES ('a2','codex','Codex','projection');",
    )
    .expect("seed");
    let atlas = build_contract_atlas(&conn).expect("atlas");
    let adapter_nodes = atlas.nodes.iter().filter(|n| n.kind == "adapter").count();
    let manages = atlas.edges.iter().filter(|e| e.label == "manages").count();
    assert_eq!(adapter_nodes, 2);
    assert_eq!(manages, 2);
    assert!(atlas.nodes.iter().any(|n| n.id == "dream-studio" && n.state == "canonical"));
}
