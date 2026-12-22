use dream_command_lib::commands::timeline::{read_timeline, TimelineQuery};
use rusqlite::Connection;

fn db() -> Connection {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch(
        "CREATE TABLE business_projects (project_id TEXT PRIMARY KEY, name TEXT);
         CREATE TABLE business_milestones (milestone_id TEXT PRIMARY KEY, project_id TEXT, title TEXT, due_date TEXT);
         CREATE TABLE business_work_orders (work_order_id TEXT PRIMARY KEY, project_id TEXT, milestone_id TEXT, title TEXT);
         CREATE TABLE business_tasks (task_id TEXT PRIMARY KEY, work_order_id TEXT, project_id TEXT, title TEXT);
         CREATE TABLE business_canonical_events (
             event_id TEXT PRIMARY KEY, event_type TEXT, event_timestamp TEXT, received_at TEXT, project_id TEXT,
             milestone_id TEXT, work_order_id TEXT, task_id TEXT, correlation_id TEXT, payload TEXT
         );
         INSERT INTO business_projects VALUES ('p1','One'),('p2','Two');
         INSERT INTO business_milestones VALUES ('m1','p1','Release','2026-12-25'),('m2','p2','No date',NULL),
             ('m3','p1','Ambiguous local time','2026-12-26T10:00:00');
         INSERT INTO business_work_orders VALUES ('w1','p1','m1','Build Timeline');
         INSERT INTO business_tasks VALUES ('t1','w1','p1','Define contract');
         INSERT INTO business_canonical_events VALUES
             ('a','task.started','2026-12-21T10:00:00.123456+00:00','2026-12-21T10:01:00Z',NULL,NULL,NULL,'t1','corr-1','private text'),
             ('b','task.completed','2026-12-21T10:00:00.123456+00:00','2026-12-21T10:01:01Z','p1',NULL,'w1','t1','corr-1','other private text'),
             ('c','project.created','2026-12-20T10:00:00+00:00','2026-12-20T10:01:00Z','p2',NULL,NULL,NULL,NULL,'private'),
             ('d','task.started','2026-12-19T10:00:00+00:00','2026-12-19T10:01:00Z','',NULL,NULL,'t1','corr-2','private');",
    ).unwrap();
    db
}

#[test]
fn timeline_scopes_links_and_pages_without_projecting_payload() {
    let db = db();
    let page = read_timeline(&db, TimelineQuery { project_id: Some("p1".into()), limit: Some(2), ..TimelineQuery::default() }).unwrap();
    assert_eq!(page.records.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), vec!["milestone_due:m1", "b"]);
    assert_eq!(page.records[0].temporal_kind, "planned");
    assert_eq!(page.records[0].time_precision, "day");
    assert_eq!(page.records[0].ingested_at, None);
    assert_eq!(page.records[1].subject_title.as_deref(), Some("Define contract"));
    assert_eq!(page.records[1].milestone_id.as_deref(), Some("m1"));
    assert_eq!(page.records[1].correlation_id.as_deref(), Some("corr-1"));
    assert!(!serde_json::to_string(&page).unwrap().contains("private text"));
    let due_page = read_timeline(&db, TimelineQuery { project_id: Some("p1".into()), limit: Some(1), ..TimelineQuery::default() }).unwrap();
    let after_due = read_timeline(&db, TimelineQuery { project_id: Some("p1".into()), cursor: due_page.next_cursor, limit: Some(1), ..TimelineQuery::default() }).unwrap();
    assert_eq!(after_due.records[0].id, "b");
    let rest = read_timeline(&db, TimelineQuery { project_id: Some("p1".into()), cursor: page.next_cursor, limit: Some(2), ..TimelineQuery::default() }).unwrap();
    assert_eq!(rest.records.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), vec!["a", "d"]);
    assert_eq!(rest.records[1].project_id.as_deref(), Some("p1"));
    assert!(rest.next_cursor.is_none());
    let all = read_timeline(&db, TimelineQuery::default()).unwrap();
    assert!(all.records.iter().any(|r| r.id == "c" && r.project_id.as_deref() == Some("p2")));
    assert!(!all.records.iter().any(|r| r.id == "milestone_due:m3"));
}

#[test]
fn timeline_rejects_invalid_scope_window_and_limit() {
    let db = db();
    assert!(read_timeline(&db, TimelineQuery { project_id: Some("missing".into()), ..TimelineQuery::default() }).is_err());
    assert!(read_timeline(&db, TimelineQuery { limit: Some(0), ..TimelineQuery::default() }).is_err());
    assert!(read_timeline(&db, TimelineQuery { from: Some("yesterday".into()), ..TimelineQuery::default() }).is_err());
    assert!(read_timeline(&db, TimelineQuery { from: Some("2026-12-25T00:00:00Z".into()), to: Some("2026-12-20T00:00:00Z".into()), ..TimelineQuery::default() }).is_err());
    let window = read_timeline(&db, TimelineQuery { from: Some("2026-12-21T00:00:00Z".into()), to: Some("2026-12-22T00:00:00Z".into()), ..TimelineQuery::default() }).unwrap();
    assert_eq!(window.records.len(), 2);
    let due_day = read_timeline(&db, TimelineQuery { from: Some("2026-12-25T12:00:00Z".into()), to: Some("2026-12-25T13:00:00Z".into()), ..TimelineQuery::default() }).unwrap();
    assert_eq!(due_day.records[0].id, "milestone_due:m1");
}
