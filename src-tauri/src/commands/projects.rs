use serde::Serialize;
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

#[tauri::command]
pub fn get_projects() -> Result<ProjectsResponse, String> {
    let db = open_db()?;

    let mut stmt = db
        .prepare(
            "SELECT p.project_id, p.name, p.description, p.status, p.updated_at,
                    (SELECT title FROM ds_milestones WHERE project_id = p.project_id AND status != 'complete' ORDER BY created_at LIMIT 1) as active_milestone,
                    (SELECT COUNT(*) FROM ds_work_orders WHERE project_id = p.project_id AND status = 'open') as open_wo_count
             FROM ds_projects p
             ORDER BY p.updated_at DESC",
        )
        .map_err(|e| e.to_string())?;

    let projects = stmt
        .query_map([], |row| {
            let open_wos: i64 = row.get(6).unwrap_or(0);
            let posture = if open_wos == 0 { "nominal" } else { "watch" }.to_string();
            let active_milestone: String = row.get::<_, Option<String>>(5)?.unwrap_or_default();
            let status: String = row.get(3)?;
            Ok(DreamProject {
                id: row.get(0)?,
                name: row.get(1)?,
                room: active_milestone,
                phase: status,
                posture,
                summary: row.get::<_, Option<String>>(2)?.unwrap_or_default(),
                signals: vec![format!("{open_wos} open work orders")],
                updated_at: row.get::<_, Option<String>>(4)?.unwrap_or_default(),
            })
        })
        .map_err(|e| e.to_string())?
        .filter_map(|r| r.ok())
        .collect();

    Ok(ProjectsResponse {
        route: "/api/dream-command/projects".to_string(),
        projects,
    })
}

#[tauri::command]
pub fn get_work_orders() -> Result<WorkOrdersResponse, String> {
    let db = open_db()?;

    let mut stmt = db
        .prepare(
            "SELECT work_order_id, title, project_id, milestone_id,
                    work_order_type, status, block_reason, updated_at
             FROM ds_work_orders
             ORDER BY updated_at DESC
             LIMIT 50",
        )
        .map_err(|e| e.to_string())?;

    let work_orders = stmt
        .query_map([], |row| {
            let status: String = row.get(5)?;
            let block_reason: Option<String> = row.get(6)?;
            let state = map_wo_state(&status, block_reason.as_deref());
            let next_action = next_action_for(&status, block_reason.as_deref());
            Ok(WorkOrder {
                id: row.get(0)?,
                title: row.get(1)?,
                project_id: row.get(2)?,
                milestone_id: row.get::<_, Option<String>>(3)?.unwrap_or_default(),
                work_order_type: row.get::<_, Option<String>>(4)?.unwrap_or_default(),
                state,
                next_action,
                updated_at: row.get::<_, Option<String>>(7)?.unwrap_or_default(),
            })
        })
        .map_err(|e| e.to_string())?
        .filter_map(|r| r.ok())
        .collect();

    Ok(WorkOrdersResponse {
        route: "/api/dream-command/work-orders".to_string(),
        work_orders,
    })
}

#[tauri::command]
pub fn get_approvals() -> Result<ApprovalsResponse, String> {
    let db = open_db()?;

    // Blocked work orders surface as approvals needing operator attention
    let mut stmt = db
        .prepare(
            "SELECT work_order_id, title, project_id, block_reason, updated_at
             FROM ds_work_orders
             WHERE status = 'blocked' OR block_reason IS NOT NULL
             ORDER BY updated_at DESC
             LIMIT 20",
        )
        .map_err(|e| e.to_string())?;

    let approvals = stmt
        .query_map([], |row| {
            let block_reason: Option<String> = row.get(3)?;
            Ok(Approval {
                id: row.get::<_, String>(0)?,
                work_order_id: row.get(0)?,
                title: row.get(1)?,
                state: "pending".to_string(),
                risk: "medium".to_string(),
                note: block_reason.unwrap_or_else(|| "Blocked — operator review required".to_string()),
            })
        })
        .map_err(|e| e.to_string())?
        .filter_map(|r| r.ok())
        .collect();

    Ok(ApprovalsResponse {
        route: "/api/dream-command/approvals".to_string(),
        approvals,
    })
}

fn map_wo_state(status: &str, block_reason: Option<&str>) -> String {
    if block_reason.is_some() {
        return "blocked".to_string();
    }
    match status {
        "open" => "ready_for_review",
        "in_progress" => "ready_for_review",
        "blocked" => "blocked",
        "complete" => "approved_placeholder",
        _ => "draft",
    }
    .to_string()
}

fn next_action_for(status: &str, block_reason: Option<&str>) -> String {
    if let Some(reason) = block_reason {
        return format!("Resolve: {reason}");
    }
    match status {
        "open" => "Run ds work-order start <id>".to_string(),
        "in_progress" => "Continue work order execution".to_string(),
        "complete" => "Work order complete".to_string(),
        _ => String::new(),
    }
}
