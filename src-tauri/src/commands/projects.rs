use serde::Serialize;
use rusqlite::Connection;
use super::db::open_db;

#[derive(Serialize)]
pub struct DreamProject {
    pub id: String,
    pub name: String,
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
const OPEN_STATUSES: &str = "'created','in_progress','blocked','in_review','pushed','ci_issues'";

#[tauri::command]
pub fn get_projects() -> Result<ProjectsResponse, String> {
    list_projects(&open_db()?)
}

#[tauri::command]
pub fn get_work_orders() -> Result<WorkOrdersResponse, String> {
    list_work_orders(&open_db()?)
}

#[tauri::command]
pub fn get_approvals() -> Result<ApprovalsResponse, String> {
    list_approvals(&open_db()?)
}

pub fn list_projects(db: &Connection) -> Result<ProjectsResponse, String> {
    let sql = format!(
        "SELECT p.project_id, p.name, p.description, p.status, p.updated_at,
                (SELECT m.title FROM business_milestones m
                  WHERE m.project_id = p.project_id AND m.status NOT IN ('complete','deleted')
                  ORDER BY m.order_index, m.created_at, m.milestone_id LIMIT 1),
                (SELECT COUNT(*) FROM business_work_orders w
                  WHERE w.project_id = p.project_id AND w.status IN ({OPEN_STATUSES}))
         FROM business_projects p
         WHERE p.status != 'deleted'
         ORDER BY p.updated_at DESC"
    );
    let mut stmt = db.prepare(&sql).map_err(|e| e.to_string())?;

    let projects = stmt
        .query_map([], |row| {
            let open_wos: i64 = row.get(6)?;
            Ok(DreamProject {
                id: row.get(0)?,
                name: row.get(1)?,
                room: row.get::<_, Option<String>>(5)?.unwrap_or_default(),
                phase: row.get(3)?,
                posture: if open_wos == 0 { "nominal" } else { "watch" }.to_string(),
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
    let sql = format!(
        "SELECT work_order_id, COALESCE(title, '(untitled)'), COALESCE(project_id, ''), COALESCE(milestone_id, ''),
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
             ORDER BY ts DESC
             LIMIT 50
         )
         ORDER BY ts DESC"
    );
    let mut stmt = db.prepare(&sql).map_err(|e| e.to_string())?;

    let work_orders = stmt
        .query_map([], |row| {
            let status: String = row.get(5)?;
            let block_reason: Option<String> = row.get(6)?;
            let id: String = row.get(0)?;
            Ok(WorkOrder {
                id: id.clone(),
                title: row.get(1)?,
                project_id: row.get(2)?,
                milestone_id: row.get(3)?,
                work_order_type: row.get(4)?,
                state: map_wo_state(&status),
                next_action: next_action_for(&status, block_reason.as_deref(), &id),
                updated_at: row.get(7)?,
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

/// Blocked work orders are the items waiting on an operator decision. Dream Studio has no
/// risk rating for them, so `risk` is "unknown" rather than an invented value.
pub fn list_approvals(db: &Connection) -> Result<ApprovalsResponse, String> {
    let mut stmt = db
        .prepare(
            "SELECT work_order_id, COALESCE(title, '(untitled)'), block_reason
             FROM business_work_orders
             WHERE status = 'blocked'
             ORDER BY COALESCE(last_updated_at, updated_at, created_at, '') DESC
             LIMIT 20",
        )
        .map_err(|e| e.to_string())?;

    let approvals = stmt
        .query_map([], |row| {
            let block_reason: Option<String> = row.get(2)?;
            Ok(Approval {
                id: row.get::<_, String>(0)?,
                work_order_id: row.get(0)?,
                title: row.get(1)?,
                state: "pending".to_string(),
                risk: "unknown".to_string(),
                note: block_reason.unwrap_or_else(|| "Blocked, operator review required".to_string()),
            })
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;

    Ok(ApprovalsResponse {
        route: "/api/dream-command/approvals".to_string(),
        approvals,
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

fn next_action_for(status: &str, block_reason: Option<&str>, id: &str) -> String {
    match status {
        "blocked" => match block_reason {
            Some(reason) => format!("Resolve: {reason}"),
            None => "Resolve the block".to_string(),
        },
        "created" => format!("Run ds work-order start {id}"),
        "in_progress" => "Continue work order execution".to_string(),
        "in_review" => "Wait for the review lanes".to_string(),
        "pushed" => "Wait for CI on the pushed work".to_string(),
        "ci_issues" => "Fix the failing CI run".to_string(),
        "closed" => "Work order closed".to_string(),
        _ => String::new(),
    }
}
