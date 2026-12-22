use dream_command_lib::commands::analytics::read_analytics_at;
use rusqlite::Connection;

fn db() -> Connection {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch("CREATE TABLE business_projects (project_id TEXT, status TEXT);
        CREATE TABLE execution_events (project_id TEXT, created_at TEXT, event_type TEXT, outcome_status TEXT);
        CREATE TABLE ai_usage_operational_records (project_id TEXT, created_at TEXT, provider TEXT, model_id TEXT,
            billing_mode TEXT, token_visibility TEXT, total_tokens INTEGER, cost_amount REAL, cost_currency TEXT, cost_visibility TEXT, cost_source TEXT);
        INSERT INTO business_projects VALUES ('p1','active'),('p2','active');").unwrap();
    db
}

fn now(db: &Connection) -> i64 {
    db.query_row("SELECT unixepoch('2026-12-21T00:00:00Z')", [], |r| r.get(0))
        .unwrap()
}

#[test]
fn analytics_is_project_scoped_and_time_bounded() {
    let db = db();
    db.execute_batch("INSERT INTO execution_events VALUES
        ('p1','2026-12-20T12:00:00Z','skill.invoked','completed'),
        ('p1','2026-12-20T13:00:00Z','workflow.invocation_recorded','recorded'),
        ('p2','2026-12-20T14:00:00Z','skill.invoked','completed'),
        ('p1','2026-12-01T12:00:00Z','skill.invoked','completed'),
        ('p1','2026-12-22T12:00:00Z','skill.invoked','completed');
        INSERT INTO ai_usage_operational_records VALUES
        ('p1','2026-12-20T12:00:00Z','claude','model-a','token_metered','exact',100,1.25,'USD','provider_reported','provider'),
        ('p1','2026-12-20T13:00:00Z','claude','model-a','subscription_plan','partial',50,9,'USD','unknown','unknown'),
        ('p2','2026-12-20T14:00:00Z','codex','model-b','token_metered','exact',200,2,'USD','estimated','estimate'),
        ('p1','2026-12-01T12:00:00Z','claude','model-a','token_metered','exact',400,4,'USD','provider_reported','provider');").unwrap();
    let scoped = read_analytics_at(&db, Some("p1"), 7, now(&db)).unwrap();
    assert_eq!(scoped.schema_version, 1);
    assert_eq!(scoped.execution.event_count, 2);
    assert_eq!(scoped.execution.by_day.len(), 1);
    assert_eq!(scoped.execution.by_day[0].count, 2);
    assert_eq!(scoped.usage.record_count, 2);
    assert_eq!(scoped.usage.token_record_count, 2);
    assert_eq!(scoped.usage.tokens.len(), 2); // exact and partial stay separate
    assert_eq!(scoped.usage.cost_record_count, 1); // unknown cost is never reported
    assert_eq!(scoped.usage.costs[0].amount, "1.25000000");
    assert_eq!(scoped.usage.costs[0].visibility, "provider_reported");
    let all = read_analytics_at(&db, None, 7, now(&db)).unwrap();
    assert_eq!(all.execution.event_count, 3);
    assert_eq!(all.usage.record_count, 3);
    assert_eq!(all.usage.costs.len(), 2); // reported and estimated cost are not combined
}

#[test]
fn analytics_reports_empty_sources_and_rejects_bad_scope() {
    let db = db();
    let empty = read_analytics_at(&db, Some("p1"), 7, now(&db)).unwrap();
    assert_eq!(empty.execution.event_count, 0);
    assert_eq!(empty.usage.record_count, 0);
    assert!(empty.usage.tokens.is_empty());
    assert!(empty.usage.costs.is_empty());
    assert!(read_analytics_at(&db, Some("missing"), 7, now(&db)).is_err());
    assert!(read_analytics_at(&db, None, 0, now(&db)).is_err());
    assert!(read_analytics_at(&db, None, 91, now(&db)).is_err());
}

#[test]
fn cost_groups_sum_decimal_values_without_binary_float_drift() {
    let db = db();
    db.execute_batch("INSERT INTO ai_usage_operational_records VALUES
        ('p1','2026-12-20T12:00:00Z','claude','model-a','token_metered','exact',1,0.1,'USD','provider_reported','provider'),
        ('p1','2026-12-20T13:00:00Z','claude','model-a','token_metered','exact',1,0.2,'USD','provider_reported','provider'),
        ('p1','2026-12-20T14:00:00Z','claude','model-a','token_metered','exact',1,0.2,'USD','estimated','estimate');").unwrap();
    let result = read_analytics_at(&db, Some("p1"), 7, now(&db)).unwrap();
    assert_eq!(result.usage.costs.len(), 2);
    assert_eq!(
        result
            .usage
            .costs
            .iter()
            .find(|g| g.visibility == "provider_reported")
            .unwrap()
            .amount,
        "0.30000000"
    );
    assert_eq!(
        result
            .usage
            .costs
            .iter()
            .find(|g| g.visibility == "estimated")
            .unwrap()
            .amount,
        "0.20000000"
    );
}
