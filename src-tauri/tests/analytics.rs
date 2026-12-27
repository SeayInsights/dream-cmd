use dream_command_lib::commands::analytics::{read_analytics_at, read_analytics_work_at};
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
    assert_eq!(empty.usage.source, "ai_usage_operational_records");
    assert_eq!(empty.usage.record_count, 0);
    assert!(empty.usage.tokens.is_empty());
    assert!(empty.usage.costs.is_empty());
    assert!(read_analytics_at(&db, Some("missing"), 7, now(&db)).is_err());
    assert!(read_analytics_at(&db, None, 0, now(&db)).is_err());
    assert!(read_analytics_at(&db, None, 366, now(&db)).is_err());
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

#[test]
fn a_session_turn_is_counted_beside_operational_usage_and_an_unpriced_turn_has_no_cost() {
    let db = db();
    db.execute_batch(
        "CREATE TABLE ai_canonical_events (event_type TEXT, event_timestamp TEXT, trace TEXT, payload TEXT);
        INSERT INTO ai_canonical_events VALUES
        ('token.consumed','2026-12-20T12:00:00Z','{\"project_id\":\"p1\"}','{\"provider\":\"claude\",\"model\":\"claude-sonnet-5\",\"input_tokens\":10,\"output_tokens\":5,\"cache_creation_input_tokens\":0,\"cache_read_input_tokens\":0,\"granularity\":\"session_turn\",\"cost_status\":\"priced\",\"cost_usd\":0.25}'),
        ('token.consumed','2026-12-20T13:00:00Z','{\"project_id\":\"p1\"}','{\"provider\":\"ollama\",\"model\":\"llama3.2:latest\",\"input_tokens\":8,\"output_tokens\":2,\"granularity\":\"session_turn\",\"cost_status\":\"unpriced\",\"cost_usd\":null}'),
        ('token.consumed','2026-12-20T14:00:00Z','{\"project_id\":\"p2\"}','{\"provider\":\"grok\",\"model\":\"grok-4\",\"input_tokens\":3,\"output_tokens\":1,\"granularity\":\"session_turn\",\"cost_status\":\"priced\",\"cost_usd\":1}'),
        ('token.consumed','2026-12-01T12:00:00Z','{\"project_id\":\"p1\"}','{\"provider\":\"claude\",\"model\":\"claude-sonnet-5\",\"input_tokens\":99,\"output_tokens\":1,\"granularity\":\"session_turn\",\"cost_status\":\"priced\",\"cost_usd\":9}');",
    )
    .unwrap();
    let scoped = read_analytics_at(&db, Some("p1"), 7, now(&db)).unwrap();
    assert_eq!(scoped.usage.source, "ai_usage_operational_records+session_turns");
    assert_eq!(scoped.usage.record_count, 2);
    assert_eq!(scoped.usage.token_record_count, 2);
    assert_eq!(scoped.usage.cost_record_count, 1);
    let claude = scoped.usage.tokens.iter().find(|group| group.provider == "claude").unwrap();
    assert_eq!(claude.total_tokens, 15);
    assert_eq!(claude.visibility, "exact");
    assert_eq!(scoped.usage.costs.len(), 1);
    assert_eq!(scoped.usage.costs[0].amount, "0.25000000");
    assert_eq!(scoped.usage.costs[0].source, "published_rate");
    let ollama = scoped.usage.tokens.iter().find(|group| group.model_id == "llama3.2:latest").unwrap();
    assert_eq!(ollama.total_tokens, 10);
}

fn hierarchy_db() -> Connection {
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch("CREATE TABLE business_projects (project_id TEXT, status TEXT);
        CREATE TABLE business_milestones (milestone_id TEXT, project_id TEXT, title TEXT, status TEXT, order_index INTEGER);
        CREATE TABLE business_work_orders (work_order_id TEXT, project_id TEXT, milestone_id TEXT, title TEXT, status TEXT, sequence_order INTEGER, created_at TEXT);
        CREATE TABLE business_tasks (task_id TEXT, project_id TEXT, work_order_id TEXT, title TEXT, status TEXT, created_at TEXT);
        CREATE TABLE execution_events (project_id TEXT, milestone_id TEXT, task_id TEXT, created_at TEXT);
        CREATE TABLE ai_usage_operational_records (project_id TEXT, milestone_id TEXT, work_order_id TEXT, task_id TEXT, created_at TEXT,
            total_tokens INTEGER, token_visibility TEXT, cost_amount REAL, cost_currency TEXT, cost_visibility TEXT, cost_source TEXT);
        INSERT INTO business_projects VALUES ('p1','active'),('p2','active');
        INSERT INTO business_milestones VALUES
            ('m1','p1','First','active',1),('m2','p1','Empty','pending',2),('other','p2','Other','active',1);
        INSERT INTO business_work_orders VALUES
            ('w1','p1','m1','Build','in_review',1,'2026-12-01'),
            ('w2','p1','m1','Plan','closed',2,'2026-12-02'),
            ('foreign','p2','other','Foreign','active',1,'2026-12-01');
        INSERT INTO business_tasks VALUES
            ('t1','p1','w1','Implement','complete','2026-12-02'),
            ('t2','p1','w1','Verify','pending','2026-12-03'),
            ('foreign-task','p2','foreign','Other task','complete','2026-12-02');
        INSERT INTO execution_events VALUES
            (NULL,NULL,'t1','2026-12-20T10:00:00Z'),
            ('p1','m1',NULL,'2026-12-20T11:00:00Z'),
            ('p2','other','foreign-task','2026-12-20T12:00:00Z'),
            ('p1','m1','t1','2026-12-01T10:00:00Z');
        INSERT INTO ai_usage_operational_records VALUES
            (NULL,NULL,'w1',NULL,'2026-12-20T10:00:00Z',100,'exact',1.2,'USD','provider_reported','provider'),
            (NULL,NULL,NULL,'t1','2026-12-20T11:00:00Z',50,'partial',NULL,NULL,'unavailable','unknown'),
            ('p1','m1',NULL,NULL,'2026-12-20T12:00:00Z',NULL,'unavailable',NULL,NULL,'unavailable','unknown'),
            ('p2','other','foreign','foreign-task','2026-12-20T13:00:00Z',900,'exact',8,'USD','provider_reported','provider');").unwrap();
    db
}

#[test]
fn analytics_work_drills_from_milestone_to_order_to_task_including_closed_work() {
    let db = hierarchy_db();
    db.execute_batch("PRAGMA query_only = ON").unwrap();
    let root = read_analytics_work_at(&db, "p1", None, None, None, 7, now(&db)).unwrap();
    assert_eq!(root.milestones.len(), 2);
    assert_eq!(root.milestones[0].work_order_count, 2);
    assert!(root.work_orders.is_empty());
    assert!(root.attribution.is_none());
    let milestone = read_analytics_work_at(&db, "p1", Some("m1"), None, None, 7, now(&db)).unwrap();
    assert_eq!(milestone.work_orders.iter().map(|w| w.status.as_str()).collect::<Vec<_>>(), ["in_review", "closed"]);
    let measured = milestone.attribution.unwrap();
    assert_eq!(measured.execution_event_count, 2);
    assert_eq!(measured.usage_record_count, 3);
    assert_eq!(measured.token_record_count, 2);
    assert_eq!(measured.cost_record_count, 1);
    let order = read_analytics_work_at(&db, "p1", Some("m1"), Some("w1"), None, 7, now(&db)).unwrap();
    assert_eq!(order.tasks.iter().map(|t| t.status.as_str()).collect::<Vec<_>>(), ["complete", "pending"]);
    let measured = order.attribution.unwrap();
    assert_eq!(measured.execution_event_count, 1);
    assert_eq!(measured.usage_record_count, 2);
    assert_eq!(measured.tokens_by_visibility.iter().map(|b| b.count).collect::<Vec<_>>(), [100, 50]);
    let task = read_analytics_work_at(&db, "p1", Some("m1"), Some("w1"), Some("t1"), 7, now(&db)).unwrap();
    let measured = task.attribution.unwrap();
    assert_eq!(measured.execution_event_count, 1);
    assert_eq!(measured.usage_record_count, 1);
    assert_eq!(measured.tokens_by_visibility[0].label, "partial");
}

#[test]
fn analytics_work_rejects_cross_project_and_invalid_nested_selections() {
    let db = hierarchy_db();
    assert!(read_analytics_work_at(&db, "p1", Some("other"), None, None, 7, now(&db)).is_err());
    assert!(read_analytics_work_at(&db, "p1", Some("m1"), Some("foreign"), None, 7, now(&db)).is_err());
    assert!(read_analytics_work_at(&db, "p1", Some("m1"), Some("w1"), Some("foreign-task"), 7, now(&db)).is_err());
    assert!(read_analytics_work_at(&db, "p1", None, Some("w1"), None, 7, now(&db)).is_err());
    assert!(read_analytics_work_at(&db, "p1", None, None, None, 366, now(&db)).is_err());
    let empty = read_analytics_work_at(&db, "p1", Some("m2"), None, None, 7, now(&db)).unwrap();
    assert!(empty.work_orders.is_empty());
    assert_eq!(empty.attribution.unwrap().usage_record_count, 0);
}

#[test]
fn analytics_work_bounds_large_child_lists_and_reports_the_cut() {
    let db = hierarchy_db();
    for number in 0..500 {
        db.execute(
            "INSERT INTO business_work_orders VALUES (?1,'p1','m1','Extra','created',NULL,'2026-12-03')",
            [format!("extra-{number:03}")],
        ).unwrap();
    }
    let result = read_analytics_work_at(&db, "p1", Some("m1"), None, None, 7, now(&db)).unwrap();
    assert_eq!(result.milestones[0].work_order_count, 502);
    assert_eq!(result.work_orders.len(), 500);
    assert!(result.work_orders_truncated);
}
