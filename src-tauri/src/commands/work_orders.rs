use super::db::open_db;
use super::projects::OPEN_STATUSES;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::collections::BTreeSet;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphMilestone {
    pub id: String,
    pub title: String,
    pub status: String,
    /// As stored; none when the milestone has no order, which Dream Studio's queue puts last.
    pub order_index: Option<i64>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphWorkOrder {
    pub id: String,
    pub title: String,
    pub status: String,
    pub work_order_type: String,
    pub milestone_id: String,
    pub sequence_order: Option<i64>,
    pub block_reason: Option<String>,
    /// As stored, empty when there is none. Dream Studio's own queue breaks ties by it, as text.
    pub created_at: String,
    pub updated_at: String,
    /// When Dream Studio recorded the close, none for work that is not closed. Unlike `updated_at`, a later edit does not move it.
    pub closed_at: Option<String>,
    /// As stored: blocker, defect, normal or backlog. Empty when Dream Studio has none.
    pub priority: String,
    /// The ids this work order waits on, as stored: sorted, without repeats, a self-dependency left in.
    pub depends_on: Vec<String>,
}

/// A work order that an open work order depends on but that is not in the open list.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Referenced {
    pub id: String,
    pub title: String,
    pub status: String,
    pub project_id: String,
    pub same_project: bool,
    /// False when the dependency names an id with no work order behind it; title, status and project are then empty.
    pub exists: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusCount {
    pub status: String,
    pub count: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphTask {
    pub id: String,
    pub work_order_id: String,
    pub title: String,
    pub status: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkOrderGraph {
    pub route: String,
    pub project_id: String,
    pub milestones: Vec<GraphMilestone>,
    /// Open work orders, kept separate for the existing Tasks panel.
    pub work_orders: Vec<GraphWorkOrder>,
    /// Closed work orders for the Board's Done column; cancelled and deleted items are not Done.
    pub closed_work_orders: Vec<GraphWorkOrder>,
    /// Cancelled work orders remain visible on the Board but never appear as Done.
    pub cancelled_work_orders: Vec<GraphWorkOrder>,
    pub tasks: Vec<GraphTask>,
    pub referenced: Vec<Referenced>,
    pub counts_by_status: Vec<StatusCount>,
}

#[tauri::command]
pub async fn get_work_order_graph(project_id: String) -> Result<WorkOrderGraph, String> {
    tauri::async_runtime::spawn_blocking(move || work_order_graph(&open_db()?, &project_id))
        .await
        .map_err(|e| format!("reading work order graph did not finish: {e}"))?
}

/// One project's open work orders with what each waits on, its milestones in stored order, the work orders those
/// dependencies point at that are not in the open list, and a count of all its work orders by status. It reads and
/// reports; ordering and judging what is waiting are the page's job.
pub fn work_order_graph(db: &Connection, project_id: &str) -> Result<WorkOrderGraph, String> {
    // "not found" only when the query ran and found nothing; any other failure is the database's, and is reported as that
    let exists: Option<i64> = db
        .query_row("SELECT 1 FROM business_projects WHERE project_id = ?1", params![project_id], |r| r.get(0))
        .optional()
        .map_err(|e| e.to_string())?;
    if exists.is_none() {
        return Err(format!("project {project_id} not found in Dream Studio"));
    }

    let mut stmt = db
        .prepare(
            "SELECT milestone_id, COALESCE(title, ''), COALESCE(status, ''), order_index
             FROM business_milestones WHERE project_id = ?1 ORDER BY order_index IS NULL, order_index, milestone_id",
        )
        .map_err(|e| e.to_string())?;
    let milestones = stmt
        .query_map(params![project_id], |row| {
            Ok(GraphMilestone { id: row.get(0)?, title: row.get(1)?, status: row.get(2)?, order_index: row.get(3)? })
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;

    let board_sql = format!(
        "SELECT work_order_id, COALESCE(title, '(untitled)'), status, COALESCE(work_order_type, ''), COALESCE(milestone_id, ''),
                sequence_order, block_reason, COALESCE(created_at, ''), COALESCE(last_updated_at, updated_at, created_at, ''), closed_at, COALESCE(priority, '')
         FROM business_work_orders WHERE project_id = ?1 AND (status IN ({OPEN_STATUSES}) OR status IN ('closed', 'cancelled'))
         ORDER BY work_order_id"
    );
    let mut stmt = db.prepare(&board_sql).map_err(|e| e.to_string())?;
    let all_work_orders = stmt
        .query_map(params![project_id], |row| {
            Ok(GraphWorkOrder {
                id: row.get(0)?,
                title: row.get(1)?,
                status: row.get(2)?,
                work_order_type: row.get(3)?,
                milestone_id: row.get(4)?,
                sequence_order: row.get(5)?,
                block_reason: row.get(6)?,
                created_at: row.get(7)?,
                updated_at: row.get(8)?,
                closed_at: row.get(9)?,
                priority: row.get(10)?,
                depends_on: Vec::new(),
            })
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    let (active_work_orders, terminal_work_orders): (Vec<_>, Vec<_>) =
        all_work_orders.into_iter().partition(|work| work.status != "closed" && work.status != "cancelled");
    let mut work_orders = active_work_orders;
    let (closed_work_orders, cancelled_work_orders): (Vec<_>, Vec<_>) =
        terminal_work_orders.into_iter().partition(|work| work.status == "closed");

    let mut stmt = db.prepare(
        "SELECT t.task_id, t.work_order_id, COALESCE(t.title, ''), COALESCE(t.status, '')
         FROM business_tasks t
         JOIN business_work_orders w ON w.work_order_id = t.work_order_id AND w.project_id = t.project_id
         WHERE t.project_id = ?1 ORDER BY t.work_order_id, t.created_at, t.task_id",
    ).map_err(|e| e.to_string())?;
    let tasks = stmt.query_map(params![project_id], |row| Ok(GraphTask {
        id: row.get(0)?, work_order_id: row.get(1)?, title: row.get(2)?, status: row.get(3)?,
    })).map_err(|e| e.to_string())?.collect::<Result<Vec<_>, _>>().map_err(|e| e.to_string())?;

    let dep_sql = format!(
        "SELECT DISTINCT d.work_order_id, d.depends_on_id
         FROM work_order_dependencies d
         JOIN business_work_orders w ON w.work_order_id = d.work_order_id
         WHERE w.project_id = ?1 AND w.status IN ({OPEN_STATUSES})
         ORDER BY d.work_order_id, d.depends_on_id"
    );
    let mut stmt = db.prepare(&dep_sql).map_err(|e| e.to_string())?;
    let pairs = stmt
        .query_map(params![project_id], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;

    let listed: BTreeSet<String> = work_orders.iter().map(|w| w.id.clone()).collect();
    let mut referenced_ids = BTreeSet::new();
    for (from, on) in pairs {
        if let Some(w) = work_orders.iter_mut().find(|w| w.id == from) {
            w.depends_on.push(on.clone());
        }
        if !listed.contains(&on) {
            referenced_ids.insert(on);
        }
    }

    let mut referenced = Vec::new();
    for id in referenced_ids {
        let found: Option<(String, String, String)> = db
            .query_row(
                "SELECT COALESCE(title, '(untitled)'), status, COALESCE(project_id, '') FROM business_work_orders WHERE work_order_id = ?1",
                params![id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()
            .map_err(|e| e.to_string())?;
        referenced.push(match found {
            Some((title, status, project)) => Referenced { same_project: project == project_id, project_id: project, title, status, id, exists: true },
            None => Referenced { id, title: String::new(), status: String::new(), project_id: String::new(), same_project: false, exists: false },
        });
    }

    let mut stmt = db
        .prepare("SELECT status, COUNT(*) FROM business_work_orders WHERE project_id = ?1 GROUP BY status ORDER BY status")
        .map_err(|e| e.to_string())?;
    let counts_by_status = stmt
        .query_map(params![project_id], |row| Ok(StatusCount { status: row.get(0)?, count: row.get(1)? }))
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;

    Ok(WorkOrderGraph {
        route: "/api/dream-command/work-order-graph".to_string(),
        project_id: project_id.to_string(),
        milestones,
        work_orders,
        closed_work_orders,
        cancelled_work_orders,
        tasks,
        referenced,
        counts_by_status,
    })
}
