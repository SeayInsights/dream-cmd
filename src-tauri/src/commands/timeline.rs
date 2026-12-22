//! Version 1 of Timeline's read boundary. It reads Dream Studio's canonical business events and
//! milestone due dates, without copying them into Dream Command or treating a due date as an event.

use super::db::open_db;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

const ROUTE: &str = "/api/dream-command/timeline/v1";
const DEFAULT_LIMIT: u16 = 200;
const MAX_LIMIT: u16 = 500;

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TimelineQuery {
    pub project_id: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
    pub cursor: Option<TimelineCursor>,
    pub limit: Option<u16>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct TimelineCursor {
    pub at: String,
    pub id: String,
}

#[derive(Debug, Serialize)]
pub struct TimelineRecord {
    pub id: String,
    pub temporal_kind: String,
    pub source: String,
    pub source_id: String,
    pub record_type: String,
    pub at: String,
    pub time_precision: String,
    pub ingested_at: Option<String>,
    pub project_id: Option<String>,
    pub milestone_id: Option<String>,
    pub work_order_id: Option<String>,
    pub task_id: Option<String>,
    pub correlation_id: Option<String>,
    pub subject_title: Option<String>,
}

#[derive(Debug, Serialize)]
pub struct TimelineSource {
    pub id: &'static str,
    pub status: &'static str,
    pub note: &'static str,
}

#[derive(Debug, Serialize)]
pub struct TimelineResponse {
    pub route: &'static str,
    pub version: u8,
    pub records: Vec<TimelineRecord>,
    pub next_cursor: Option<TimelineCursor>,
    pub sources: Vec<TimelineSource>,
}

#[tauri::command]
pub fn get_timeline(query: TimelineQuery) -> Result<TimelineResponse, String> {
    read_timeline(&open_db()?, query)
}

fn valid_instant(db: &Connection, name: &str, value: &str) -> Result<f64, String> {
    // SQLite parses RFC 3339 offsets as instants. The T and zone requirement rejects date-only
    // values, whose implicit midnight would silently move an investigation window.
    let bytes = value.as_bytes();
    let has_offset = bytes.len() >= 6
        && matches!(bytes[bytes.len() - 6], b'+' | b'-')
        && bytes[bytes.len() - 3] == b':';
    if !value.contains('T') || !(value.ends_with('Z') || has_offset) {
        return Err(format!(
            "{name} must be an RFC 3339 instant with a time zone"
        ));
    }
    db.query_row("SELECT julianday(?1)", params![value], |row| {
        row.get::<_, Option<f64>>(0)
    })
    .map_err(|e| e.to_string())?
    .ok_or_else(|| format!("{name} must be an RFC 3339 instant with a time zone"))
}

/// Reads a descending page. The tuple (instant, original timestamp, id) is the cursor key:
/// the original text and id retain stable order when SQLite's Julian-day value has less
/// precision than two source events. The same key is used by the next page's predicate.
pub fn read_timeline(db: &Connection, query: TimelineQuery) -> Result<TimelineResponse, String> {
    let limit = query.limit.unwrap_or(DEFAULT_LIMIT);
    if limit == 0 || limit > MAX_LIMIT {
        return Err(format!("limit must be between 1 and {MAX_LIMIT}"));
    }
    if let Some(project_id) = &query.project_id {
        if project_id.trim().is_empty() {
            return Err("projectId cannot be empty; omit it for all projects".to_string());
        }
        let found: Option<i64> = db
            .query_row(
                "SELECT 1 FROM business_projects WHERE project_id = ?1",
                params![project_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        if found.is_none() {
            return Err(format!("project {project_id} not found in Dream Studio"));
        }
    }
    let from = query
        .from
        .as_deref()
        .map(|value| valid_instant(db, "from", value))
        .transpose()?;
    let to = query
        .to
        .as_deref()
        .map(|value| valid_instant(db, "to", value))
        .transpose()?;
    if matches!((from, to), (Some(from), Some(to)) if from >= to) {
        return Err("from must be earlier than to".to_string());
    }
    if let Some(cursor) = &query.cursor {
        if cursor.id.is_empty() {
            return Err("cursor.id cannot be empty".to_string());
        }
        // A milestone due marker can be a calendar date, not an instant. Its returned cursor
        // must still advance the next page without turning that date into a midnight deadline.
        let cursor_time: Option<f64> = db
            .query_row("SELECT julianday(?1)", params![cursor.at], |row| row.get(0))
            .map_err(|e| e.to_string())?;
        if cursor_time.is_none()
            || (!cursor.at.contains('T') && !cursor.id.starts_with("milestone_due:"))
        {
            return Err("cursor.at must be a source timestamp or milestone due date".to_string());
        }
    }

    // The canonical payload is deliberately excluded. It can contain arbitrary tool or owner
    // text; the timeline needs provenance and links, while detail readers remain source-owned.
    let event_scope = if query.project_id.is_some() {
        "WHERE (e.project_id = ?1
           OR (e.project_id IS NULL AND (t.project_id = ?1 OR w.project_id = ?1 OR m.project_id = ?1))
           OR (e.project_id = '' AND (t.project_id = ?1 OR w.project_id = ?1 OR m.project_id = ?1)))"
    } else {
        ""
    };
    let milestone_scope = if query.project_id.is_some() {
        "AND m.project_id = ?1"
    } else {
        ""
    };
    let sql = r#"
        WITH records AS (
            SELECT e.event_id AS id, 'actual' AS temporal_kind,
                   'dream_studio.business_canonical_events' AS source,
                   e.event_id AS source_id, e.event_type AS record_type, e.event_timestamp AS at,
                   'instant' AS time_precision, e.received_at AS ingested_at,
                   COALESCE(NULLIF(e.project_id, ''), t.project_id, w.project_id, m.project_id) AS project_id,
                   COALESCE(NULLIF(e.milestone_id, ''), w.milestone_id) AS milestone_id,
                   COALESCE(NULLIF(e.work_order_id, ''), t.work_order_id) AS work_order_id,
                   e.task_id AS task_id, e.correlation_id AS correlation_id,
                   COALESCE(NULLIF(t.title, ''), NULLIF(w.title, ''), NULLIF(m.title, ''), NULLIF(p.name, '')) AS subject_title
            FROM business_canonical_events e
            LEFT JOIN business_tasks t ON t.task_id = e.task_id
            LEFT JOIN business_work_orders w ON w.work_order_id = COALESCE(NULLIF(e.work_order_id, ''), t.work_order_id)
            LEFT JOIN business_milestones m ON m.milestone_id = COALESCE(NULLIF(e.milestone_id, ''), w.milestone_id)
            LEFT JOIN business_projects p ON p.project_id = COALESCE(NULLIF(e.project_id, ''), t.project_id, w.project_id, m.project_id)
            /* EVENT_SCOPE */

            UNION ALL

            SELECT 'milestone_due:' || m.milestone_id, 'planned',
                   'dream_studio.business_milestones', m.milestone_id, 'milestone_due', trim(m.due_date),
                   CASE WHEN length(trim(m.due_date)) = 10 THEN 'day' ELSE 'instant' END, NULL,
                   m.project_id, m.milestone_id, NULL, NULL, NULL, m.title
            FROM business_milestones m
            WHERE m.due_date IS NOT NULL AND trim(m.due_date) != ''
              AND julianday(m.due_date) IS NOT NULL
              AND (length(trim(m.due_date)) = 10
                   OR (instr(m.due_date, 'T') > 0
                       AND (substr(trim(m.due_date), -1) = 'Z'
                            OR substr(trim(m.due_date), -6, 1) IN ('+', '-'))))
              /* MILESTONE_SCOPE */
        )
        SELECT id, temporal_kind, source, source_id, record_type, at, time_precision, ingested_at, project_id, milestone_id,
               work_order_id, task_id, correlation_id, subject_title
        FROM records
        WHERE (?2 IS NULL OR CASE WHEN time_precision = 'day'
                  THEN julianday(date(at), '+1 day') > julianday(?2)
                  ELSE julianday(at) >= julianday(?2) END)
          AND (?3 IS NULL OR julianday(at) < julianday(?3))
          AND (?4 IS NULL OR (julianday(at), at, id) < (julianday(?4), ?4, ?5))
        ORDER BY julianday(at) DESC, at DESC, id DESC
        LIMIT ?6
    "#
    .replace("/* EVENT_SCOPE */", event_scope)
    .replace("/* MILESTONE_SCOPE */", milestone_scope);
    let mut statement = db.prepare(&sql).map_err(|e| e.to_string())?;
    let mut records = statement
        .query_map(
            params![
                query.project_id.as_deref(),
                query.from.as_deref(),
                query.to.as_deref(),
                query.cursor.as_ref().map(|c| c.at.as_str()),
                query.cursor.as_ref().map(|c| c.id.as_str()),
                i64::from(limit) + 1
            ],
            |row| {
                Ok(TimelineRecord {
                    id: row.get(0)?,
                    temporal_kind: row.get(1)?,
                    source: row.get(2)?,
                    source_id: row.get(3)?,
                    record_type: row.get(4)?,
                    at: row.get(5)?,
                    time_precision: row.get(6)?,
                    ingested_at: row.get(7)?,
                    project_id: row.get(8)?,
                    milestone_id: row.get(9)?,
                    work_order_id: row.get(10)?,
                    task_id: row.get(11)?,
                    correlation_id: row.get(12)?,
                    subject_title: row.get(13)?,
                })
            },
        )
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    let has_more = records.len() > usize::from(limit);
    records.truncate(usize::from(limit));
    let next_cursor = if has_more {
        records.last().map(|r| TimelineCursor {
            at: r.at.clone(),
            id: r.id.clone(),
        })
    } else {
        None
    };

    Ok(TimelineResponse {
        route: ROUTE,
        version: 1,
        records,
        next_cursor,
        sources: vec![
            TimelineSource { id: "dream_studio.business_canonical_events", status: "available", note: "Actual canonical business events; payload text is not projected." },
            TimelineSource { id: "dream_studio.business_milestones", status: "available", note: "Only unambiguous stored due dates become planned markers; local times without a zone are omitted." },
            TimelineSource { id: "dream_command.session_events", status: "not_connected", note: "The separate supervisor log has no project-scoped Timeline reader yet." },
            TimelineSource { id: "dream_command.approval_audit", status: "not_connected", note: "Approval decisions are in the separate audit log; blocked work orders are not approvals." },
            TimelineSource { id: "git.commits", status: "not_connected", note: "A repository and revision range must be chosen before commits can be correlated." },
            TimelineSource { id: "dream_studio.workflow_schedule", status: "not_connected", note: "Workflow definitions are not scheduled executions." },
            TimelineSource { id: "estimates", status: "not_connected", note: "No authoritative forecast or cost estimate source is connected." },
        ],
    })
}
