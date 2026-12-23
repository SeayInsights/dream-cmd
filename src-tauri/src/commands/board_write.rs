//! Typed Board transitions. Dream Studio remains the writer; this command only checks the
//! selected project's current view, invokes a fixed Dream Studio operation, and reads it back.

use super::db::{dream_studio_db_path, open_db_at};
use super::ds_write::{supports_flag, write_confirmed, DreamStudio, Limits};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::time::Duration;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BoardTransitionRequest {
    pub project_id: String,
    pub work_order_id: String,
    pub expected_status: String,
    pub expected_updated_at: String,
    pub action: BoardTransition,
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum BoardTransition {
    ReadyForReview,
    ForceClose,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BoardTransitionResult {
    pub status: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BoardCapabilities {
    pub force_close_with_reason: bool,
    pub governed_board_changes: bool,
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BoardChangeAction { Review, Pushed, Block, Unblock, SetOrder, AddDep, RemoveDep }

impl BoardChangeAction {
    fn cli_name(self) -> &'static str {
        match self { Self::Review => "review", Self::Pushed => "pushed", Self::Block => "block",
            Self::Unblock => "unblock", Self::SetOrder => "set_order", Self::AddDep => "add_dep", Self::RemoveDep => "remove_dep" }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BoardChangeRequest {
    pub project_id: String,
    pub work_order_id: String,
    pub expected_status: String,
    pub expected_updated_at: String,
    pub action: BoardChangeAction,
    pub value: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BoardChangeResult { pub status: String, pub updated_at: String }

fn current(db: &Connection, request: &BoardTransitionRequest) -> Result<(String, String), String> {
    db.query_row(
        "SELECT status, COALESCE(last_updated_at, updated_at, created_at, '')
         FROM business_work_orders WHERE project_id = ?1 AND work_order_id = ?2",
        params![request.project_id, request.work_order_id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )
    .optional()
    .map_err(|e| format!("Board could not read the work order: {e}"))?
    .ok_or_else(|| "This work order is not in the selected project. Refresh the Board.".to_string())
}

fn validate(db: &Connection, request: &BoardTransitionRequest) -> Result<String, String> {
    let (status, updated_at) = current(db, request)?;
    if status != request.expected_status || updated_at != request.expected_updated_at {
        return Err("This work order changed since the Board loaded. Refresh it before moving it.".into());
    }
    match request.action {
        BoardTransition::ReadyForReview if status != "in_progress" => {
            Err("Only work in progress can be sent to review.".into())
        }
        BoardTransition::ForceClose if matches!(status.as_str(), "closed" | "cancelled" | "deleted") => {
            Err("A completed or retired work order cannot be force-closed again.".into())
        }
        BoardTransition::ForceClose if request.reason.as_ref().is_none_or(|reason| reason.trim().is_empty()) => {
            Err("Write why you are force-closing this work order.".into())
        }
        _ => Ok(status),
    }
}

fn event_read_back(db_path: &Path, request: &BoardTransitionRequest, token: &str) -> Result<bool, String> {
    let db = open_db_at(db_path)?;
    let (status, _) = current(&db, request)?;
    let expected = match request.action { BoardTransition::ReadyForReview => "in_review", BoardTransition::ForceClose => "closed" };
    if status != expected { return Ok(false); }
    let marker = format!("%{token}%");
    let found = match request.action {
        BoardTransition::ReadyForReview => db.query_row(
            "SELECT 1 FROM business_canonical_events WHERE project_id = ?1 AND work_order_id = ?2
             AND event_type = 'work_order.review_requested' AND json_extract(payload, '$.note') LIKE ?3 LIMIT 1",
            params![request.project_id, request.work_order_id, marker], |row| row.get::<_, i64>(0),
        ).optional(),
        BoardTransition::ForceClose => db.query_row(
            "SELECT 1 FROM business_work_order_artifacts WHERE work_order_id = ?1 AND kind = 'operator_decision'
             AND instance_key = 'close' AND content LIKE ?2 LIMIT 1",
            params![request.work_order_id, marker], |row| row.get::<_, i64>(0),
        ).optional(),
    }.map_err(|e| format!("Board could not confirm Dream Studio's write: {e}"))?;
    Ok(found.is_some())
}

fn governed_read_back(db_path: &Path, request: &BoardChangeRequest, token: &str) -> Result<Option<BoardChangeResult>, String> {
    let db = open_db_at(db_path)?;
    let instance_key = format!("board:{token}");
    let row: Option<(String, String)> = db.query_row(
        "SELECT json_extract(a.content, '$.status'), json_extract(a.content, '$.updated_at')
         FROM business_work_order_artifacts a
         JOIN business_work_orders w ON w.work_order_id = a.work_order_id
         WHERE a.work_order_id = ?1 AND a.kind = 'operator_decision' AND a.instance_key = ?2
         AND w.project_id = ?3 AND w.status = json_extract(a.content, '$.status')
         AND COALESCE(w.last_updated_at, w.updated_at, w.created_at, '') = json_extract(a.content, '$.updated_at')
         AND json_extract(a.content, '$.action') = ?4 AND json_extract(a.content, '$.caller') = 'Dream Command operator'",
        params![request.work_order_id, instance_key, request.project_id, request.action.cli_name()],
        |row| Ok((row.get(0)?, row.get(1)?)),
    ).optional().map_err(|e| format!("Board could not confirm Dream Studio's write: {e}"))?;
    Ok(row.map(|(status, updated_at)| BoardChangeResult { status, updated_at }))
}

fn governed_args(request: &BoardChangeRequest, token: &str) -> Vec<String> {
    vec![
        "work-order".into(), "board-change".into(), request.work_order_id.clone(),
        "--project".into(), request.project_id.clone(), "--action".into(), request.action.cli_name().into(),
        "--expected-status".into(), request.expected_status.clone(),
        "--expected-updated-at".into(), request.expected_updated_at.clone(),
        "--request-id".into(), token.into(), "--caller".into(), "Dream Command operator".into(),
        "--value".into(), request.value.clone(),
    ]
}

fn change_with(db_path: &Path, ds: &DreamStudio, request: BoardChangeRequest) -> Result<BoardChangeResult, String> {
    let db = open_db_at(db_path)?;
    let precheck = BoardTransitionRequest { project_id: request.project_id.clone(), work_order_id: request.work_order_id.clone(),
        expected_status: request.expected_status.clone(), expected_updated_at: request.expected_updated_at.clone(),
        action: BoardTransition::ReadyForReview, reason: None };
    let (status, updated_at) = current(&db, &precheck)?;
    if status != request.expected_status || updated_at != request.expected_updated_at {
        return Err("This work order changed since the Board loaded. Refresh it before editing.".into());
    }
    drop(db);
    let limits = Limits { read_back_wait: Duration::from_secs(3), ..Limits::default() };
    let mut confirmed = None;
    write_confirmed(ds, &limits, |token| governed_args(&request, token.as_str()), |token| {
        confirmed = governed_read_back(db_path, &request, token.as_str())?;
        Ok(confirmed.is_some())
    })
        .map_err(|error| error.to_string())?;
    confirmed.ok_or_else(|| "The Board change was confirmed but its result could not be read.".into())
}

fn transition_with(db_path: &Path, ds: &DreamStudio, request: BoardTransitionRequest) -> Result<BoardTransitionResult, String> {
    if request.action == BoardTransition::ReadyForReview {
        let result = change_with(db_path, ds, BoardChangeRequest {
            project_id: request.project_id, work_order_id: request.work_order_id,
            expected_status: request.expected_status, expected_updated_at: request.expected_updated_at,
            action: BoardChangeAction::Review, value: "Ready for review from Dream Command Board".into(),
        })?;
        return Ok(BoardTransitionResult { status: result.status });
    }
    let db = open_db_at(db_path)?;
    validate(&db, &request)?;
    drop(db);

    let reason = request.reason.as_deref().unwrap_or("").trim();
    let limits = Limits { read_back_wait: Duration::from_secs(10), ..Limits::default() };
    write_confirmed(ds, &limits, |token| match request.action {
        BoardTransition::ReadyForReview => vec![
            "work-order".into(), "review".into(), request.work_order_id.clone(), "--note".into(),
            format!("Dream Command Board request {}", token.as_str()),
        ],
        BoardTransition::ForceClose => vec![
            "work-order".into(), "close".into(), request.work_order_id.clone(), "--message".into(),
            format!("{reason}\n\nDream Command Board request {}", token.as_str()),
        ],
    }, |token| event_read_back(db_path, &request, token.as_str()))
        .map_err(|error| {
            let message = error.to_string();
            if request.action == BoardTransition::ForceClose && message.contains("unrecognized arguments: --message") {
                "The installed Dream Studio does not support reasoned operator close yet. Update Dream Studio, then retry.".into()
            } else { message }
        })?;
    Ok(BoardTransitionResult { status: match request.action { BoardTransition::ReadyForReview => "in_review", BoardTransition::ForceClose => "closed" }.into() })
}

#[tauri::command]
pub async fn board_transition(request: BoardTransitionRequest) -> Result<BoardTransitionResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let ds = DreamStudio::locate().map_err(|error| error.to_string())?;
        transition_with(&dream_studio_db_path()?, &ds, request)
    }).await.map_err(|error| format!("Board write did not finish: {error}"))?
}

#[tauri::command]
pub async fn board_change(request: BoardChangeRequest) -> Result<BoardChangeResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let ds = DreamStudio::locate().map_err(|error| error.to_string())?;
        change_with(&dream_studio_db_path()?, &ds, request)
    }).await.map_err(|error| format!("Board change did not finish: {error}"))?
}

#[tauri::command]
pub async fn board_capabilities() -> Result<BoardCapabilities, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let ds = DreamStudio::locate().map_err(|error| error.to_string())?;
        let supported = supports_flag(&ds, &["work-order", "close", "--help"], "--message").map_err(|error| error.to_string())?;
        let board = supports_flag(&ds, &["work-order", "--help"], "board-change").map_err(|error| error.to_string())?;
        Ok(BoardCapabilities { force_close_with_reason: supported, governed_board_changes: board })
    }).await.map_err(|error| format!("Board capabilities could not be read: {error}"))?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(action: BoardTransition) -> BoardTransitionRequest {
        BoardTransitionRequest { project_id: "p1".into(), work_order_id: "w1".into(),
            expected_status: "in_progress".into(), expected_updated_at: "new".into(), action, reason: None }
    }

    fn db() -> Connection {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE business_work_orders (work_order_id TEXT, project_id TEXT, status TEXT, last_updated_at TEXT, updated_at TEXT, created_at TEXT);
            INSERT INTO business_work_orders VALUES ('w1', 'p1', 'in_progress', 'new', 'old', 'old');").unwrap();
        db
    }

    #[test]
    fn selected_project_and_stale_view_are_checked_before_any_write() {
        let db = db();
        let mut move_it = request(BoardTransition::ReadyForReview);
        assert!(validate(&db, &move_it).is_ok());
        move_it.project_id = "p2".into();
        assert!(validate(&db, &move_it).unwrap_err().contains("selected project"));
        move_it.project_id = "p1".into();
        move_it.expected_updated_at = "old".into();
        assert!(validate(&db, &move_it).unwrap_err().contains("changed since"));
    }

    #[test]
    fn a_user_message_is_required_for_an_operator_close() {
        let db = db();
        let mut move_it = request(BoardTransition::ForceClose);
        assert!(validate(&db, &move_it).unwrap_err().contains("Write why"));
        move_it.reason = Some("  ".into());
        assert!(validate(&db, &move_it).unwrap_err().contains("Write why"));
        move_it.reason = Some("Superseded by another order".into());
        assert!(validate(&db, &move_it).is_ok());
    }

    #[test]
    fn governed_command_carries_version_scope_caller_and_unique_request() {
        let request = BoardChangeRequest { project_id: "p1".into(), work_order_id: "w1".into(),
            expected_status: "in_progress".into(), expected_updated_at: "old-version".into(),
            action: BoardChangeAction::AddDep, value: "w2".into() };
        let args = governed_args(&request, "board-unique-1");
        assert_eq!(args, vec!["work-order", "board-change", "w1", "--project", "p1", "--action", "add_dep",
            "--expected-status", "in_progress", "--expected-updated-at", "old-version", "--request-id",
            "board-unique-1", "--caller", "Dream Command operator", "--value", "w2"]);
    }
}
