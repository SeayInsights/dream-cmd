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
    if !(1..=90).contains(&days) {
        return Err("Analytics window must be from 1 to 90 days".into());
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
    let costs = costs_by_key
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
    Ok(AnalyticsResponse {
        schema_version: 1,
        scope,
        execution,
        usage: UsageMetrics {
            source: "ai_usage_operational_records",
            record_count,
            token_record_count,
            cost_record_count,
            tokens,
            costs,
        },
    })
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
