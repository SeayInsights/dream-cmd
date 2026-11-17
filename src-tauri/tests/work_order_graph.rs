// The work-order graph for one project, read from Dream Studio's SQLite through the same read-only bridge: the project's open
// work orders with what each waits on, its milestones in order, the work orders those dependencies point at that are not in
// the open list (closed, from another project, or not there at all), and a count of the project's work orders by status.
// Nothing here orders or judges: that is the page's job. These run against a copy of the real schema, never the live file.

use dream_command_lib::commands::work_orders::work_order_graph;
use rusqlite::Connection;

fn db(name: &str, extra: &str) -> Connection {
    let path = std::env::temp_dir().join(format!("dream-command-wog-{}-{}.db", name, std::process::id()));
    let _ = std::fs::remove_file(&path);
    let conn = Connection::open(&path).expect("create temp db");
    conn.execute_batch(&format!(
        "CREATE TABLE business_projects (project_id TEXT, name TEXT, status TEXT);
         CREATE TABLE business_milestones (milestone_id TEXT, project_id TEXT, title TEXT, status TEXT, order_index INTEGER);
         CREATE TABLE business_work_orders (work_order_id TEXT, project_id TEXT, milestone_id TEXT, title TEXT, status TEXT,
                                            work_order_type TEXT, block_reason TEXT, sequence_order INTEGER,
                                            updated_at TEXT, last_updated_at TEXT, created_at TEXT);
         CREATE TABLE work_order_dependencies (work_order_id TEXT, depends_on_id TEXT, created_at TEXT);
         INSERT INTO business_projects VALUES ('p1','Alpha','active'), ('p2','Beta','active');
         INSERT INTO business_milestones VALUES ('m1','p1','Second','pending',1), ('m2','p1','First','pending',0), ('mx','p2','Elsewhere','pending',0);
         {extra}"
    ))
    .expect("seed");
    conn
}

fn wo(id: &str, project: &str, milestone: &str, title: &str, status: &str, seq: Option<i64>, reason: Option<&str>) -> String {
    let seq = seq.map(|n| n.to_string()).unwrap_or_else(|| "NULL".to_string());
    let reason = reason.map(|r| format!("'{r}'")).unwrap_or_else(|| "NULL".to_string());
    format!(
        "INSERT INTO business_work_orders (work_order_id, project_id, milestone_id, title, status, work_order_type, block_reason, sequence_order, updated_at)
         VALUES ('{id}','{project}','{milestone}','{title}','{status}','infrastructure',{reason},{seq},'2026-10-19 09:00:00');"
    )
}

fn dep(from: &str, on: &str) -> String {
    format!("INSERT INTO work_order_dependencies VALUES ('{from}','{on}','2026-10-19');")
}

fn seed(rows: &[String]) -> String {
    rows.join("\n")
}

#[test]
fn lists_only_this_projects_open_work_orders() {
    let conn = db(
        "open",
        &seed(&[
            wo("a", "p1", "m1", "Open", "created", Some(10), None),
            wo("b", "p1", "m1", "Going", "in_progress", Some(20), None),
            wo("c", "p1", "m1", "Reviewing", "in_review", None, None),
            wo("d", "p1", "m1", "Pushed", "pushed", None, None),
            wo("e", "p1", "m1", "Red", "ci_issues", None, None),
            wo("f", "p1", "m1", "Stuck", "blocked", None, Some("waiting on review")),
            wo("g", "p1", "m1", "Done", "closed", None, None),
            wo("h", "p1", "m1", "Dropped", "cancelled", None, None),
            wo("i", "p1", "m1", "Removed", "deleted", None, None),
            wo("j", "p2", "mx", "Other project", "created", None, None),
        ]),
    );
    let graph = work_order_graph(&conn, "p1").expect("graph");
    let mut ids: Vec<_> = graph.work_orders.iter().map(|w| w.id.clone()).collect();
    ids.sort();
    assert_eq!(ids, ["a", "b", "c", "d", "e", "f"]);
}

#[test]
fn carries_each_ones_status_sequence_milestone_type_and_block_reason_as_stored() {
    let conn = db(
        "fields",
        &seed(&[wo("a", "p1", "m2", "Alpha task", "blocked", Some(30), Some("waiting on review")), wo("b", "p1", "m1", "No sequence", "created", None, None)]),
    );
    let graph = work_order_graph(&conn, "p1").expect("graph");
    let a = graph.work_orders.iter().find(|w| w.id == "a").unwrap();
    assert_eq!(a.title, "Alpha task");
    assert_eq!(a.status, "blocked");
    assert_eq!(a.milestone_id, "m2");
    assert_eq!(a.work_order_type, "infrastructure");
    assert_eq!(a.sequence_order, Some(30));
    assert_eq!(a.block_reason.as_deref(), Some("waiting on review"));
    let b = graph.work_orders.iter().find(|w| w.id == "b").unwrap();
    assert_eq!(b.sequence_order, None);
    assert_eq!(b.block_reason, None);
}

#[test]
fn milestones_of_this_project_only_in_their_stored_order() {
    let conn = db("milestones", &seed(&[wo("a", "p1", "m1", "x", "created", None, None)]));
    let graph = work_order_graph(&conn, "p1").expect("graph");
    let ids: Vec<_> = graph.milestones.iter().map(|m| (m.id.as_str(), m.title.as_str(), m.order_index)).collect();
    // the ids sort the other way round from the stored order, so only the stored order can give this
    assert_eq!(ids, [("m2", "First", 0), ("m1", "Second", 1)]);
}

#[test]
fn attaches_what_each_work_order_waits_on_sorted_and_without_duplicates() {
    let conn = db(
        "deps",
        &seed(&[
            wo("a", "p1", "m1", "a", "created", None, None),
            wo("b", "p1", "m1", "b", "created", None, None),
            wo("c", "p1", "m1", "c", "created", None, None),
            dep("c", "b"),
            dep("c", "a"),
            dep("c", "a"),
            dep("b", "a"),
        ]),
    );
    let graph = work_order_graph(&conn, "p1").expect("graph");
    let of = |id: &str| graph.work_orders.iter().find(|w| w.id == id).unwrap().depends_on.clone();
    assert_eq!(of("a"), Vec::<String>::new());
    assert_eq!(of("b"), ["a"]);
    assert_eq!(of("c"), ["a", "b"]);
}

#[test]
fn gives_the_work_orders_a_dependency_points_at_that_are_not_in_the_open_list() {
    let conn = db(
        "referenced",
        &seed(&[
            wo("a", "p1", "m1", "open", "created", None, None),
            wo("done", "p1", "m1", "Finished one", "closed", None, None),
            wo("gone", "p1", "m1", "Dropped one", "cancelled", None, None),
            wo("far", "p2", "mx", "In another project", "in_progress", None, None),
            dep("a", "done"),
            dep("a", "gone"),
            dep("a", "far"),
            dep("a", "nowhere"),
        ]),
    );
    let graph = work_order_graph(&conn, "p1").expect("graph");
    let r = |id: &str| graph.referenced.iter().find(|w| w.id == id).unwrap_or_else(|| panic!("no referenced {id}"));
    assert_eq!((r("done").title.as_str(), r("done").status.as_str(), r("done").same_project, r("done").exists), ("Finished one", "closed", true, true));
    assert_eq!((r("gone").status.as_str(), r("gone").same_project, r("gone").exists), ("cancelled", true, true));
    assert_eq!((r("far").status.as_str(), r("far").project_id.as_str(), r("far").same_project, r("far").exists), ("in_progress", "p2", false, true));
    assert_eq!((r("nowhere").exists, r("nowhere").status.as_str(), r("nowhere").title.as_str()), (false, "", ""));
    assert_eq!(graph.referenced.len(), 4, "only the four that are depended on");
}

#[test]
fn does_not_list_as_referenced_a_work_order_already_in_the_open_list() {
    let conn = db(
        "no-dup",
        &seed(&[wo("a", "p1", "m1", "a", "created", None, None), wo("b", "p1", "m1", "b", "created", None, None), dep("b", "a")]),
    );
    let graph = work_order_graph(&conn, "p1").expect("graph");
    assert!(graph.referenced.is_empty());
}

#[test]
fn ignores_dependency_rows_of_work_orders_that_are_not_listed() {
    let conn = db(
        "ignored",
        &seed(&[wo("a", "p1", "m1", "a", "created", None, None), wo("done", "p1", "m1", "done", "closed", None, None), wo("old", "p1", "m1", "old", "closed", None, None), dep("done", "old")]),
    );
    let graph = work_order_graph(&conn, "p1").expect("graph");
    assert!(graph.referenced.is_empty(), "a closed work order's own dependencies are not this page's business");
}

#[test]
fn passes_a_self_dependency_through_as_it_is_for_the_page_to_flag() {
    let conn = db("self", &seed(&[wo("a", "p1", "m1", "a", "created", None, None), dep("a", "a")]));
    let graph = work_order_graph(&conn, "p1").expect("graph");
    assert_eq!(graph.work_orders[0].depends_on, ["a"]);
    assert!(graph.referenced.is_empty());
}

#[test]
fn counts_all_of_the_projects_work_orders_by_status_including_the_ones_not_listed() {
    let conn = db(
        "counts",
        &seed(&[
            wo("a", "p1", "m1", "a", "created", None, None),
            wo("b", "p1", "m1", "b", "created", None, None),
            wo("c", "p1", "m1", "c", "closed", None, None),
            wo("d", "p1", "m1", "d", "closed", None, None),
            wo("e", "p1", "m1", "e", "closed", None, None),
            wo("f", "p1", "m1", "f", "cancelled", None, None),
            wo("g", "p1", "m1", "g", "deleted", None, None),
            wo("h", "p2", "mx", "other", "closed", None, None),
        ]),
    );
    let graph = work_order_graph(&conn, "p1").expect("graph");
    let count = |s: &str| graph.counts_by_status.iter().find(|c| c.status == s).map(|c| c.count).unwrap_or(0);
    assert_eq!((count("created"), count("closed"), count("cancelled"), count("deleted"), count("in_progress")), (2, 3, 1, 1, 0));
}

#[test]
fn a_project_that_does_not_exist_is_an_error_not_an_empty_page() {
    let conn = db("missing", "");
    let err = work_order_graph(&conn, "nope").expect_err("unknown project");
    assert!(err.contains("not found"), "{err}");
    assert!(err.contains("nope"), "{err}");
}

#[test]
fn a_project_with_nothing_open_gives_empty_lists_not_an_error() {
    let conn = db("empty", &seed(&[wo("c", "p1", "m1", "c", "closed", None, None)]));
    let graph = work_order_graph(&conn, "p1").expect("graph");
    assert!(graph.work_orders.is_empty());
    assert!(graph.referenced.is_empty());
    assert_eq!(graph.counts_by_status.len(), 1);
}

#[test]
fn a_work_order_with_no_title_or_milestone_still_lists_with_stand_in_text_from_the_bridge() {
    let conn = db("nulls", "INSERT INTO business_work_orders (work_order_id, project_id, status) VALUES ('n','p1','created');");
    let graph = work_order_graph(&conn, "p1").expect("graph");
    let n = &graph.work_orders[0];
    assert_eq!(n.title, "(untitled)");
    assert_eq!(n.milestone_id, "");
    assert_eq!(n.work_order_type, "");
}

#[test]
fn reads_only_it_cannot_write() {
    let conn = db("ro-check", &seed(&[wo("a", "p1", "m1", "a", "created", None, None)]));
    let before: i64 = conn.query_row("SELECT COUNT(*) FROM business_work_orders", [], |r| r.get(0)).unwrap();
    let _ = work_order_graph(&conn, "p1").expect("graph");
    let after: i64 = conn.query_row("SELECT COUNT(*) FROM business_work_orders", [], |r| r.get(0)).unwrap();
    assert_eq!(before, after);
}

#[test]
fn sends_camel_case_json_so_the_page_needs_no_conversion() {
    let conn = db(
        "json",
        &seed(&[wo("a", "p1", "m1", "a", "created", Some(5), Some("why")), dep("a", "nowhere")]),
    );
    let graph = work_order_graph(&conn, "p1").expect("graph");
    let json = serde_json::to_value(&graph).expect("serialises");
    for key in ["projectId", "milestones", "workOrders", "referenced", "countsByStatus"] {
        assert!(json.get(key).is_some(), "missing {key} in {json}");
    }
    let w = &json["workOrders"][0];
    for key in ["id", "title", "status", "workOrderType", "milestoneId", "sequenceOrder", "blockReason", "updatedAt", "dependsOn"] {
        assert!(w.get(key).is_some(), "work order lacks {key}: {w}");
    }
    let r = &json["referenced"][0];
    for key in ["id", "title", "status", "projectId", "sameProject", "exists"] {
        assert!(r.get(key).is_some(), "referenced lacks {key}: {r}");
    }
    assert!(json["milestones"][0].get("orderIndex").is_some());
    assert!(json.get("project_id").is_none() && w.get("depends_on").is_none(), "no snake_case keys");
}
