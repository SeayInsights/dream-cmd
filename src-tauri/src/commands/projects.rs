use serde::Serialize;
use rusqlite::Connection;
use super::db::open_db;

#[derive(Serialize)]
pub struct DreamProject {
    pub id: String,
    pub name: String,
    pub path: Option<String>,
    pub room: String,
    pub phase: String,
    pub posture: String,
    pub summary: String,
    pub signals: Vec<String>,
    pub updated_at: String,
}

#[derive(Serialize)]
pub struct ProjectsResponse {
    pub route: String,
    pub projects: Vec<DreamProject>,
}

#[derive(Serialize)]
pub struct WorkOrder {
    pub id: String,
    pub title: String,
    pub project_id: String,
    pub milestone_id: String,
    pub work_order_type: String,
    pub state: String,
    pub status: String,
    pub next_action: String,
    pub updated_at: String,
}

#[derive(Serialize)]
pub struct WorkOrdersResponse {
    pub route: String,
    pub work_orders: Vec<WorkOrder>,
}

#[derive(Serialize)]
pub struct Approval {
    pub id: String,
    pub work_order_id: String,
    pub title: String,
    pub state: String,
    pub risk: String,
    pub note: String,
}

#[derive(Serialize)]
pub struct ApprovalsResponse {
    pub route: String,
    pub approvals: Vec<Approval>,
}

// Dream Studio statuses that count as open work. Terminal states (closed, cancelled,
// deleted) are not open; cancelled and deleted records are also hidden from listings.
pub const OPEN_STATUSES: &str = "'created','in_progress','blocked','in_review','pushed','ci_issues'";

#[tauri::command]
pub async fn get_projects() -> Result<ProjectsResponse, String> {
    tauri::async_runtime::spawn_blocking(|| list_projects(&open_db()?))
        .await
        .map_err(|e| format!("reading projects did not finish: {e}"))?
}

#[tauri::command]
pub async fn get_work_orders() -> Result<WorkOrdersResponse, String> {
    tauri::async_runtime::spawn_blocking(|| list_work_orders(&open_db()?))
        .await
        .map_err(|e| format!("reading work orders did not finish: {e}"))?
}

#[tauri::command]
pub async fn get_approvals() -> Result<ApprovalsResponse, String> {
    tauri::async_runtime::spawn_blocking(|| list_approvals(&open_db()?))
        .await
        .map_err(|e| format!("reading approvals did not finish: {e}"))?
}

pub fn list_projects(db: &Connection) -> Result<ProjectsResponse, String> {
    // Older Dream Studio fixtures and installs may predate project_path. A missing
    // path stays absent; this bridge never invents or stores another mapping.
    let has_project_path: bool = db
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM pragma_table_info('business_projects') WHERE name = 'project_path')",
            [],
            |row| row.get(0),
        )
        .map_err(|e| e.to_string())?;
    let path_column = if has_project_path { "p.project_path" } else { "NULL" };
    let sql = format!(
        "SELECT p.project_id, p.name, p.description, p.status, p.updated_at,
                (SELECT m.title FROM business_milestones m
                  WHERE m.project_id = p.project_id AND m.status NOT IN ('complete','deleted')
                  ORDER BY m.order_index, m.created_at, m.milestone_id LIMIT 1),
                (SELECT COUNT(*) FROM business_work_orders w
                  WHERE w.project_id = p.project_id AND w.status IN ({OPEN_STATUSES})),
                (SELECT COUNT(*) FROM business_work_orders w
                  WHERE w.project_id = p.project_id AND w.status = 'blocked'),
                {path_column}
         FROM business_projects p
         WHERE p.status != 'deleted'
         ORDER BY COALESCE(julianday(p.updated_at), 0) DESC, p.name"
    );
    let mut stmt = db.prepare(&sql).map_err(|e| e.to_string())?;

    let projects = stmt
        .query_map([], |row| {
            let open_wos: i64 = row.get(6)?;
            let blocked_wos: i64 = row.get(7)?;
            let status: String = row.get(3)?;
            Ok(DreamProject {
                id: row.get(0)?,
                name: row.get(1)?,
                path: row.get(8)?,
                room: row.get::<_, Option<String>>(5)?.unwrap_or_default(),
                phase: status.clone(),
                // Posture is assessed for active projects only; a paused or archived project has no
                // current posture to report.
                posture: if status != "active" {
                    "unknown"
                } else if blocked_wos > 0 {
                    "blocked"
                } else if open_wos > 0 {
                    "watch"
                } else {
                    "nominal"
                }
                .to_string(),
                summary: row.get::<_, Option<String>>(2)?.unwrap_or_default(),
                signals: vec![format!("{open_wos} open work orders")],
                updated_at: row.get::<_, Option<String>>(4)?.unwrap_or_default(),
            })
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;

    Ok(ProjectsResponse {
        route: "/api/dream-command/projects".to_string(),
        projects,
    })
}

pub fn list_work_orders(db: &Connection) -> Result<WorkOrdersResponse, String> {
    // Every open work order (a cap here hid most of a busy project's work), plus the 50 most
    // recently touched closed ones. Timestamps fall back through last_updated_at, updated_at and
    // created_at because many real rows have a NULL updated_at.
    // SQLite only allows a bare column in the ORDER BY of a compound select, so the union is
    // wrapped and ordered by instant (julianday) rather than by text: real rows mix the
    // "YYYY-MM-DD HH:MM:SS" and ISO "T...+00:00" forms, which do not sort together as text.
    let sql = format!(
        "SELECT * FROM (
             SELECT work_order_id, COALESCE(title, '(untitled)'), COALESCE(project_id, ''), COALESCE(milestone_id, ''),
                    COALESCE(work_order_type, ''), status, block_reason,
                    COALESCE(last_updated_at, updated_at, created_at, '') AS ts
             FROM business_work_orders
             WHERE status IN ({OPEN_STATUSES})
             UNION ALL
             SELECT * FROM (
                 SELECT work_order_id, COALESCE(title, '(untitled)'), COALESCE(project_id, ''), COALESCE(milestone_id, ''),
                        COALESCE(work_order_type, ''), status, block_reason,
                        COALESCE(last_updated_at, updated_at, created_at, '') AS ts
                 FROM business_work_orders
                 WHERE status = 'closed'
                 ORDER BY julianday(COALESCE(last_updated_at, updated_at, created_at)) DESC, work_order_id
                 LIMIT 50
             )
         )
         ORDER BY julianday(ts) DESC, work_order_id"
    );
    let mut stmt = db.prepare(&sql).map_err(|e| e.to_string())?;

    let work_orders = stmt
        .query_map([], |row| {
            let status: String = row.get(5)?;
            let block_reason: Option<String> = row.get(6)?;
            let ts: String = row.get(7)?;
            let id: String = row.get(0)?;
            Ok(WorkOrder {
                id: id.clone(),
                title: row.get(1)?,
                project_id: row.get(2)?,
                milestone_id: row.get(3)?,
                work_order_type: row.get(4)?,
                state: map_wo_state(&status),
                next_action: next_action_for(&status, block_reason.as_deref(), &ts),
                status,
                updated_at: ts,
            })
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;

    Ok(WorkOrdersResponse {
        route: "/api/dream-command/work-orders".to_string(),
        work_orders,
    })
}

/// Dream Studio records no approval requests, and a blocked work order is blocked, not waiting
/// on an approval, so listing it as a pending approval was invented. Blocked work shows in the
/// work-order list with its reason. This stays empty until Dream Command's own approval gate
/// (ADR 0007) writes real requests.
pub fn list_approvals(_db: &Connection) -> Result<ApprovalsResponse, String> {
    Ok(ApprovalsResponse {
        route: "/api/dream-command/approvals".to_string(),
        approvals: Vec::new(),
    })
}

fn map_wo_state(status: &str) -> String {
    match status {
        "blocked" => "blocked",
        "in_review" | "pushed" | "ci_issues" => "ready_for_review",
        "closed" => "approved_placeholder",
        _ => "draft", // created, in_progress and anything unrecognised
    }
    .to_string()
}

/// What the record says, not a recommendation: Dream Studio has no column for a recommended
/// action, and a canned instruction read as one for work stuck in review for weeks.
fn next_action_for(status: &str, block_reason: Option<&str>, last_updated: &str) -> String {
    match status {
        "blocked" => match block_reason {
            Some(reason) if !reason.trim().is_empty() => format!("Blocked: {reason}"),
            _ => "Blocked, no reason recorded".to_string(),
        },
        "created" => "Not started".to_string(),
        "closed" => "Closed".to_string(),
        other if last_updated.is_empty() => other.to_string(),
        other => format!("{other}, last updated {last_updated}"),
    }
}
