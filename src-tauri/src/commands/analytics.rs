//! Bounded, read-only Analytics projections from Dream Studio authority. Counts are events,
//! never inferred tasks or billable requests. Missing usage and cost rows remain missing.

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::collections::BTreeMap;

use super::db::{now_epoch_secs, open_db};

#[derive(Serialize)]
pub struct AnalyticsScope {
    pub project_id: Option<String>,
    pub from: String,
    pub to: String,
    pub days: u32,
}

#[derive(Serialize)]
pub struct CountBucket {
    pub label: String,
    pub count: i64,
}

#[derive(Serialize)]
pub struct ExecutionMetrics {
    pub source: &'static str,
    pub event_count: i64,
    pub by_day: Vec<CountBucket>,
    pub by_type: Vec<CountBucket>,
    pub by_outcome: Vec<CountBucket>,
}

#[derive(Serialize)]
pub struct TokenGroup {
    pub provider: String,
    pub model_id: String,
    pub billing_mode: String,
    pub visibility: String,
    pub total_tokens: i64,
    pub record_count: i64,
}

#[derive(Serialize)]
pub struct CostGroup {
    pub currency: String,
    pub billing_mode: String,
    pub visibility: String,
    pub source: String,
    /// Decimal units, to eight places. Never a floating-point sum.
    pub amount: String,
    pub record_count: i64,
}

#[derive(Serialize)]
pub struct UsageMetrics {
    pub source: &'static str,
    pub record_count: i64,
    pub token_record_count: i64,
    pub cost_record_count: i64,
    pub tokens: Vec<TokenGroup>,
    pub costs: Vec<CostGroup>,
}

#[derive(Serialize)]
pub struct AnalyticsResponse {
    pub schema_version: u32,
    pub scope: AnalyticsScope,
    pub execution: ExecutionMetrics,
    pub usage: UsageMetrics,
}

const WORK_LIST_LIMIT: usize = 500;

#[derive(Serialize)]
pub struct AnalyticsMilestone {
    pub id: String,
    pub title: String,
    pub status: String,
    pub work_order_count: i64,
}

#[derive(Serialize)]
pub struct AnalyticsWorkOrder {
    pub id: String,
    pub title: String,
    pub status: String,
    pub task_count: i64,
}

#[derive(Serialize)]
pub struct AnalyticsTask {
    pub id: String,
    pub title: String,
    pub status: String,
}

#[derive(Serialize)]
pub struct WorkAttribution {
    pub execution_source: &'static str,
    pub usage_source: &'static str,
    pub execution_event_count: i64,
    pub by_day: Vec<CountBucket>,
    pub usage_record_count: i64,
    pub token_record_count: i64,
    pub cost_record_count: i64,
    pub tokens_by_visibility: Vec<CountBucket>,
}

#[derive(Serialize)]
pub struct AnalyticsWorkResponse {
    pub schema_version: u32,
    pub project_id: String,
    pub from: String,
    pub to: String,
    pub days: u32,
    pub milestones: Vec<AnalyticsMilestone>,
    pub work_orders: Vec<AnalyticsWorkOrder>,
    pub tasks: Vec<AnalyticsTask>,
    pub milestones_truncated: bool,
    pub work_orders_truncated: bool,
    pub tasks_truncated: bool,
    pub attribution: Option<WorkAttribution>,
}

#[tauri::command]
pub fn get_analytics_work(
    project_id: String,
    milestone_id: Option<String>,
    work_order_id: Option<String>,
    task_id: Option<String>,
    days: Option<u32>,
) -> Result<AnalyticsWorkResponse, String> {
    read_analytics_work_at(
        &open_db()?,
        &project_id,
        milestone_id.as_deref(),
        work_order_id.as_deref(),
        task_id.as_deref(),
        days.unwrap_or(30),
        now_epoch_secs(),
    )
}

/// Load only the selected branch of Dream Studio's work hierarchy. IDs remain
/// Dream Studio IDs; this projection does not own or infer work state.
pub fn read_analytics_work_at(
    db: &Connection,
    project_id: &str,
    milestone_id: Option<&str>,
    work_order_id: Option<&str>,
    task_id: Option<&str>,
    days: u32,
    now: i64,
) -> Result<AnalyticsWorkResponse, String> {
    if !(1..=365).contains(&days) || project_id.is_empty() || project_id.len() > 128 {
        return Err("Invalid Analytics work scope".into());
    }
    if [milestone_id, work_order_id, task_id]
        .iter()
        .flatten()
        .any(|id| id.is_empty() || id.len() > 128)
        || work_order_id.is_some() && milestone_id.is_none()
        || task_id.is_some() && work_order_id.is_none()
    {
        return Err("Invalid Analytics work selection".into());
    }
    let project_exists: Option<i64> = db
        .query_row(
            "SELECT 1 FROM business_projects WHERE project_id = ?1 AND status != 'deleted'",
            [project_id],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    if project_exists.is_none() {
        return Err("Analytics project not found".into());
    }
    if let Some(id) = milestone_id {
        let found: Option<i64> = db.query_row(
            "SELECT 1 FROM business_milestones WHERE milestone_id = ?1 AND project_id = ?2",
            params![id, project_id], |row| row.get(0)
        ).optional().map_err(|e| e.to_string())?;
        if found.is_none() { return Err("Analytics milestone not found in project".into()); }
    }
    if let Some(id) = work_order_id {
        let found: Option<i64> = db.query_row(
            "SELECT 1 FROM business_work_orders WHERE work_order_id = ?1 AND milestone_id = ?2 AND project_id = ?3",
            params![id, milestone_id, project_id], |row| row.get(0)
        ).optional().map_err(|e| e.to_string())?;
        if found.is_none() { return Err("Analytics work order not found in milestone".into()); }
    }
    if let Some(id) = task_id {
        let found: Option<i64> = db.query_row(
            "SELECT 1 FROM business_tasks WHERE task_id = ?1 AND work_order_id = ?2 AND project_id = ?3",
            params![id, work_order_id, project_id], |row| row.get(0)
        ).optional().map_err(|e| e.to_string())?;
        if found.is_none() { return Err("Analytics task not found in work order".into()); }
    }

    let stamp = |epoch: i64| -> Result<String, String> {
        db.query_row("SELECT strftime('%Y-%m-%dT%H:%M:%SZ', ?1, 'unixepoch')", [epoch], |row| row.get(0))
            .map_err(|e| e.to_string())
    };
    let from = stamp(now - i64::from(days) * 86_400)?;
    let to = stamp(now)?;
    let mut stmt = db.prepare(
        "SELECT m.milestone_id, m.title, m.status,
                (SELECT COUNT(*) FROM business_work_orders w WHERE w.project_id = m.project_id AND w.milestone_id = m.milestone_id)
         FROM business_milestones m WHERE m.project_id = ?1
         ORDER BY m.order_index IS NULL, m.order_index, m.milestone_id LIMIT 501"
    ).map_err(|e| e.to_string())?;
    let mut milestones = stmt.query_map([project_id], |row| Ok(AnalyticsMilestone {
        id: row.get(0)?, title: row.get(1)?, status: row.get(2)?, work_order_count: row.get(3)?
    })).map_err(|e| e.to_string())?.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?;
    let milestones_truncated = milestones.len() > WORK_LIST_LIMIT;
    milestones.truncate(WORK_LIST_LIMIT);

    let mut work_orders = Vec::new();
    if let Some(id) = milestone_id {
        let mut stmt = db.prepare(
            "SELECT w.work_order_id, COALESCE(w.title, '(untitled)'), w.status,
                    (SELECT COUNT(*) FROM business_tasks t WHERE t.work_order_id = w.work_order_id AND t.project_id = w.project_id)
             FROM business_work_orders w WHERE w.project_id = ?1 AND w.milestone_id = ?2
             ORDER BY w.sequence_order IS NULL, w.sequence_order, w.created_at, w.work_order_id LIMIT 501"
        ).map_err(|e| e.to_string())?;
        work_orders = stmt.query_map(params![project_id, id], |row| Ok(AnalyticsWorkOrder {
            id: row.get(0)?, title: row.get(1)?, status: row.get(2)?, task_count: row.get(3)?
        })).map_err(|e| e.to_string())?.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?;
    }
    let work_orders_truncated = work_orders.len() > WORK_LIST_LIMIT;
    work_orders.truncate(WORK_LIST_LIMIT);

    let mut tasks = Vec::new();
    if let Some(id) = work_order_id {
        let mut stmt = db.prepare(
            "SELECT task_id, title, status FROM business_tasks WHERE project_id = ?1 AND work_order_id = ?2
             ORDER BY created_at, task_id LIMIT 501"
        ).map_err(|e| e.to_string())?;
        tasks = stmt.query_map(params![project_id, id], |row| Ok(AnalyticsTask {
            id: row.get(0)?, title: row.get(1)?, status: row.get(2)?
        })).map_err(|e| e.to_string())?.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?;
    }
    let tasks_truncated = tasks.len() > WORK_LIST_LIMIT;
    tasks.truncate(WORK_LIST_LIMIT);

    let attribution = if let Some(id) = task_id.or(work_order_id).or(milestone_id) {
        Some(read_work_attribution(db, project_id, id, task_id, work_order_id, &from, &to)?)
    } else { None };
    Ok(AnalyticsWorkResponse {
        schema_version: 1, project_id: project_id.to_owned(), from, to, days, milestones, work_orders, tasks,
        milestones_truncated, work_orders_truncated, tasks_truncated, attribution,
    })
}

fn read_work_attribution(
    db: &Connection,
    project_id: &str,
    id: &str,
    task_id: Option<&str>,
    work_order_id: Option<&str>,
    from: &str,
    to: &str,
) -> Result<WorkAttribution, String> {
    let task_link = "SELECT t.task_id FROM business_tasks t JOIN business_work_orders w ON w.work_order_id = t.work_order_id WHERE w.project_id = ?4 AND w.milestone_id = ?3";
    let event_match = if task_id.is_some() {
        "e.task_id = ?3 AND ?4 IS NOT NULL".to_string()
    } else if work_order_id.is_some() {
        "e.task_id IN (SELECT task_id FROM business_tasks WHERE project_id = ?4 AND work_order_id = ?3)".to_string()
    } else {
        format!("(e.milestone_id = ?3 OR e.task_id IN ({task_link}))")
    };
    let usage_match = if task_id.is_some() {
        "u.task_id = ?3 AND ?4 IS NOT NULL".to_string()
    } else if work_order_id.is_some() {
        "(u.work_order_id = ?3 OR u.task_id IN (SELECT task_id FROM business_tasks WHERE project_id = ?4 AND work_order_id = ?3))".to_string()
    } else {
        format!("(u.milestone_id = ?3 OR u.work_order_id IN (SELECT work_order_id FROM business_work_orders WHERE project_id = ?4 AND milestone_id = ?3) OR u.task_id IN ({task_link}))")
    };
    let event_where = format!("julianday(e.created_at) >= julianday(?1) AND julianday(e.created_at) < julianday(?2) AND {event_match}");
    let usage_where = format!("julianday(u.created_at) >= julianday(?1) AND julianday(u.created_at) < julianday(?2) AND {usage_match}");
    let execution_event_count = db.query_row(
        &format!("SELECT COUNT(*) FROM execution_events e WHERE {event_where}"),
        params![from, to, id, project_id], |row| row.get(0)
    ).map_err(|e| e.to_string())?;
    let mut stmt = db.prepare(&format!("SELECT date(e.created_at), COUNT(*) FROM execution_events e WHERE {event_where} GROUP BY 1 ORDER BY 1"))
        .map_err(|e| e.to_string())?;
    let by_day = stmt.query_map(params![from, to, id, project_id], |row| Ok(CountBucket {
        label: row.get(0)?, count: row.get(1)?
    })).map_err(|e| e.to_string())?.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?;
    let (usage_record_count, token_record_count, cost_record_count) = db.query_row(
        &format!("SELECT COUNT(*), COUNT(CASE WHEN u.total_tokens IS NOT NULL AND u.token_visibility IN ('exact','partial','estimated') THEN 1 END), COUNT(CASE WHEN u.cost_amount IS NOT NULL AND u.cost_currency IS NOT NULL AND TRIM(u.cost_currency) != '' AND u.cost_visibility IN ('exact','provider_reported','estimated','allocated_subscription_cost') AND u.cost_source NOT IN ('unknown','unavailable') THEN 1 END) FROM ai_usage_operational_records u WHERE {usage_where}"),
        params![from, to, id, project_id], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?))
    ).map_err(|e| e.to_string())?;
    let mut stmt = db.prepare(&format!("SELECT u.token_visibility, SUM(u.total_tokens) FROM ai_usage_operational_records u WHERE {usage_where} AND u.total_tokens IS NOT NULL AND u.token_visibility IN ('exact','partial','estimated') GROUP BY 1 ORDER BY 1"))
        .map_err(|e| e.to_string())?;
    let tokens_by_visibility = stmt.query_map(params![from, to, id, project_id], |row| Ok(CountBucket {
        label: row.get(0)?, count: row.get(1)?
    })).map_err(|e| e.to_string())?.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?;
    Ok(WorkAttribution {
        execution_source: "execution_events", usage_source: "ai_usage_operational_records", execution_event_count,
        by_day, usage_record_count, token_record_count, cost_record_count, tokens_by_visibility,
    })
}

#[tauri::command]
pub fn get_analytics(
    project_id: Option<String>,
    days: Option<u32>,
) -> Result<AnalyticsResponse, String> {
    read_analytics_at(
        &open_db()?,
        project_id.as_deref(),
        days.unwrap_or(7),
        now_epoch_secs(),
    )
}

pub fn read_analytics_at(
    db: &Connection,
    project_id: Option<&str>,
    days: u32,
    now: i64,
) -> Result<AnalyticsResponse, String> {
    if !(1..=365).contains(&days) {
        return Err("Analytics window must be from 1 to 365 days".into());
    }
    if let Some(id) = project_id {
        if id.is_empty() || id.len() > 128 {
            return Err("Invalid Analytics project ID".into());
        }
        let exists: Option<i64> = db
            .query_row(
                "SELECT 1 FROM business_projects WHERE project_id = ?1 AND status != 'deleted'",
                [id],
                |r| r.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        if exists.is_none() {
            return Err("Analytics project not found".into());
        }
    }
    let from_epoch = now - i64::from(days) * 86_400;
    let stamp = |epoch: i64| -> Result<String, String> {
        db.query_row(
            "SELECT strftime('%Y-%m-%dT%H:%M:%SZ', ?1, 'unixepoch')",
            [epoch],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())
    };
    let scope = AnalyticsScope {
        project_id: project_id.map(str::to_owned),
        from: stamp(from_epoch)?,
        to: stamp(now)?,
        days,
    };
    let event_where = "julianday(created_at) >= julianday(?1) AND julianday(created_at) < julianday(?2) AND (?3 IS NULL OR project_id = ?3)";
    let usage_where = "julianday(created_at) >= julianday(?1) AND julianday(created_at) < julianday(?2) AND (?3 IS NULL OR project_id = ?3)";
    let args = params![scope.from, scope.to, project_id];
    let event_count: i64 = db
        .query_row(
            &format!("SELECT COUNT(*) FROM execution_events WHERE {event_where}"),
            args,
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    let buckets = |table: &str,
                   expression: &str,
                   where_clause: &str|
     -> Result<Vec<CountBucket>, String> {
        let sql = format!(
            "SELECT {expression}, COUNT(*) FROM {table} WHERE {where_clause} GROUP BY 1 ORDER BY 1"
        );
        let mut stmt = db.prepare(&sql).map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![scope.from, scope.to, project_id], |r| {
                Ok(CountBucket {
                    label: r
                        .get::<_, Option<String>>(0)?
                        .unwrap_or_else(|| "unknown".into()),
                    count: r.get(1)?,
                })
            })
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        Ok(rows)
    };
    let execution = ExecutionMetrics {
        source: "execution_events",
        event_count,
        by_day: buckets("execution_events", "date(created_at)", event_where)?,
        by_type: buckets("execution_events", "event_type", event_where)?,
        by_outcome: buckets("execution_events", "outcome_status", event_where)?,
    };
    let (record_count, token_record_count, cost_record_count): (i64, i64, i64) = db.query_row(
        &format!("SELECT COUNT(*), COUNT(CASE WHEN total_tokens IS NOT NULL AND token_visibility IN ('exact','partial','estimated') THEN 1 END), COUNT(CASE WHEN cost_amount IS NOT NULL AND cost_currency IS NOT NULL AND TRIM(cost_currency) != '' AND cost_visibility IN ('exact','provider_reported','estimated','allocated_subscription_cost') AND cost_source NOT IN ('unknown','unavailable') THEN 1 END) FROM ai_usage_operational_records WHERE {usage_where}"),
        params![scope.from, scope.to, project_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))
    ).map_err(|e| e.to_string())?;
    let tokens = {
        let mut stmt = db.prepare(&format!("SELECT COALESCE(provider,'unknown'), COALESCE(model_id,'unknown'), COALESCE(billing_mode,'unknown'), token_visibility, SUM(total_tokens), COUNT(*) FROM ai_usage_operational_records WHERE {usage_where} AND total_tokens IS NOT NULL AND token_visibility IN ('exact','partial','estimated') GROUP BY 1,2,3,4 ORDER BY 1,2,3,4")).map_err(|e| e.to_string())?;
        let rows = stmt
            .query_map(params![scope.from, scope.to, project_id], |r| {
                Ok(TokenGroup {
                    provider: r.get(0)?,
                    model_id: r.get(1)?,
                    billing_mode: r.get(2)?,
                    visibility: r.get(3)?,
                    total_tokens: r.get(4)?,
                    record_count: r.get(5)?,
                })
            })
            .map_err(|e| e.to_string())?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| e.to_string())?;
        rows
    };
    let mut costs_by_key: BTreeMap<(String, String, String, String), (i128, i64)> = BTreeMap::new();
    let mut stmt = db.prepare(&format!("SELECT cost_currency, COALESCE(billing_mode,'unknown'), cost_visibility, cost_source, CAST(cost_amount AS TEXT) FROM ai_usage_operational_records WHERE {usage_where} AND cost_amount IS NOT NULL AND cost_currency IS NOT NULL AND TRIM(cost_currency) != '' AND cost_visibility IN ('exact','provider_reported','estimated','allocated_subscription_cost') AND cost_source NOT IN ('unknown','unavailable')")).map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![scope.from, scope.to, project_id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
            ))
        })
        .map_err(|e| e.to_string())?;
    for row in rows {
        let (currency, billing_mode, visibility, source, raw_amount) =
            row.map_err(|e| e.to_string())?;
        let value = decimal_eight(&raw_amount)?;
        let entry = costs_by_key
            .entry((currency, billing_mode, visibility, source))
            .or_insert((0, 0));
        entry.0 = entry
            .0
            .checked_add(value)
            .ok_or("Analytics cost sum overflow")?;
        entry.1 += 1;
    }
    let mut costs: Vec<CostGroup> = costs_by_key
        .into_iter()
        .map(
            |((currency, billing_mode, visibility, source), (amount, record_count))| CostGroup {
                currency,
                billing_mode,
                visibility,
                source,
                amount: format_decimal_eight(amount),
                record_count,
            },
        )
        .collect();
    let mut tokens = tokens;
    let mut record_count = record_count;
    let mut token_record_count = token_record_count;
    let mut cost_record_count = cost_record_count;
    let session_rows = session_turn_rows(db, &scope.from, &scope.to, project_id)?;
    let source = if session_rows.is_empty() {
        "ai_usage_operational_records"
    } else {
        "ai_usage_operational_records+session_turns"
    };
    for row in session_rows {
        record_count += 1;
        if row.total_tokens >= 0 {
            token_record_count += 1;
            add_token(
                &mut tokens,
                TokenGroup {
                    provider: row.provider,
                    model_id: row.model_id,
                    billing_mode: "unavailable".into(),
                    visibility: "exact".into(),
                    total_tokens: row.total_tokens,
                    record_count: 1,
                },
            );
        }
        if let Some(amount) = row.priced_usd {
            cost_record_count += 1;
            add_cost(&mut costs, amount)?;
        }
    }
    tokens.sort_by(|left, right| {
        (&left.provider, &left.model_id, &left.billing_mode, &left.visibility).cmp(&(
            &right.provider,
            &right.model_id,
            &right.billing_mode,
            &right.visibility,
        ))
    });
    costs.sort_by(|left, right| {
        (&left.currency, &left.billing_mode, &left.visibility, &left.source).cmp(&(
            &right.currency,
            &right.billing_mode,
            &right.visibility,
            &right.source,
        ))
    });
    Ok(AnalyticsResponse {
        schema_version: 1,
        scope,
        execution,
        usage: UsageMetrics {
            source,
            record_count,
            token_record_count,
            cost_record_count,
            tokens,
            costs,
        },
    })
}

struct SessionTurn {
    provider: String,
    model_id: String,
    total_tokens: i64,
    priced_usd: Option<String>,
}

fn session_turn_rows(db: &Connection, from: &str, to: &str, project_id: Option<&str>) -> Result<Vec<SessionTurn>, String> {
    let present: Option<i64> = db
        .query_row(
            "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'ai_canonical_events'",
            [],
            |row| row.get(0),
        )
        .optional()
        .map_err(|e| e.to_string())?;
    if present.is_none() {
        return Ok(Vec::new());
    }
    let mut statement = db
        .prepare(
            "SELECT COALESCE(json_extract(payload, '$.provider'), 'unknown'), COALESCE(json_extract(payload, '$.model'), 'unknown'), COALESCE(json_extract(payload, '$.input_tokens'), 0) + COALESCE(json_extract(payload, '$.output_tokens'), 0) + COALESCE(json_extract(payload, '$.cache_creation_input_tokens'), 0) + COALESCE(json_extract(payload, '$.cache_read_input_tokens'), 0), json_extract(payload, '$.cost_status'), CAST(json_extract(payload, '$.cost_usd') AS TEXT) FROM ai_canonical_events WHERE event_type = 'token.consumed' AND json_extract(payload, '$.granularity') = 'session_turn' AND julianday(event_timestamp) >= julianday(?1) AND julianday(event_timestamp) < julianday(?2) AND (?3 IS NULL OR json_extract(trace, '$.project_id') = ?3)",
        )
        .map_err(|e| e.to_string())?;
    let rows = statement
        .query_map(params![from, to, project_id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, Option<String>>(3)?,
                row.get::<_, Option<String>>(4)?,
            ))
        })
        .map_err(|e| e.to_string())?;
    let mut turns = Vec::new();
    for row in rows {
        let (provider, model_id, total_tokens, status, cost) = row.map_err(|e| e.to_string())?;
        let priced_usd = if status.as_deref() == Some("priced") {
            cost.filter(|text| !text.is_empty() && text != "null")
        } else {
            None
        };
        turns.push(SessionTurn { provider, model_id, total_tokens, priced_usd });
    }
    Ok(turns)
}

fn add_token(tokens: &mut Vec<TokenGroup>, group: TokenGroup) {
    if let Some(existing) = tokens.iter_mut().find(|item| {
        item.provider == group.provider && item.model_id == group.model_id && item.billing_mode == group.billing_mode && item.visibility == group.visibility
    }) {
        existing.total_tokens += group.total_tokens;
        existing.record_count += group.record_count;
    } else {
        tokens.push(group);
    }
}

fn add_cost(costs: &mut Vec<CostGroup>, raw_amount: String) -> Result<(), String> {
    let value = decimal_eight(&raw_amount)?;
    if let Some(existing) = costs.iter_mut().find(|item| {
        item.currency == "USD" && item.billing_mode == "unavailable" && item.visibility == "exact" && item.source == "published_rate"
    }) {
        let sum = decimal_eight(&existing.amount)?.checked_add(value).ok_or("Analytics cost sum overflow")?;
        existing.amount = format_decimal_eight(sum);
        existing.record_count += 1;
    } else {
        costs.push(CostGroup {
            currency: "USD".into(),
            billing_mode: "unavailable".into(),
            visibility: "exact".into(),
            source: "published_rate".into(),
            amount: format_decimal_eight(value),
            record_count: 1,
        });
    }
    Ok(())
}

fn decimal_eight(raw: &str) -> Result<i128, String> {
    let (mantissa, exponent) = match raw.find(['e', 'E']) {
        Some(pos) => (
            &raw[..pos],
            raw[pos + 1..]
                .parse::<i32>()
                .map_err(|_| "Invalid Analytics cost exponent")?,
        ),
        None => (raw, 0),
    };
    let negative = mantissa.starts_with('-');
    let unsigned = mantissa.trim_start_matches(['-', '+']);
    let (whole, fraction) = unsigned.split_once('.').unwrap_or((unsigned, ""));
    if whole.is_empty() && fraction.is_empty()
        || !whole
            .bytes()
            .chain(fraction.bytes())
            .all(|b| b.is_ascii_digit())
    {
        return Err("Invalid Analytics cost amount".into());
    }
    let digits = format!("{whole}{fraction}");
    let mut value = digits
        .parse::<i128>()
        .map_err(|_| "Analytics cost amount overflow")?;
    let places = fraction.len() as i32 - exponent;
    let scale = 8 - places;
    if scale >= 0 {
        let multiplier = 10_i128
            .checked_pow(scale as u32)
            .ok_or("Analytics cost scale overflow")?;
        value = value
            .checked_mul(multiplier)
            .ok_or("Analytics cost amount overflow")?;
    } else {
        let divisor = 10_i128
            .checked_pow((-scale) as u32)
            .ok_or("Analytics cost scale overflow")?;
        if value % divisor != 0 {
            return Err("Analytics cost exceeds eight decimal places".into());
        }
        value /= divisor;
    }
    Ok(if negative { -value } else { value })
}

fn format_decimal_eight(value: i128) -> String {
    let sign = if value < 0 { "-" } else { "" };
    let magnitude = value.unsigned_abs();
    format!(
        "{sign}{}.{:08}",
        magnitude / 100_000_000,
        magnitude % 100_000_000
    )
}
