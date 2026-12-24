//! Typed Board transitions. Dream Studio remains the writer; this command only checks the
//! selected project's current view, invokes a fixed Dream Studio operation, and reads it back.

use super::db::{dream_studio_db_path, open_db_at};
use super::ds_write::{run_existing_request, supports_flag, write_confirmed, DreamStudio, Limits};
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
    CloseWithReason,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BoardTransitionResult {
    pub status: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BoardCapabilities {
    pub reasoned_close: bool,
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

    fn from_cli(value: &str) -> Option<Self> {
        match value {
            "review" => Some(Self::Review), "pushed" => Some(Self::Pushed),
            "block" => Some(Self::Block), "unblock" => Some(Self::Unblock),
            "set_order" => Some(Self::SetOrder), "add_dep" => Some(Self::AddDep),
            "remove_dep" => Some(Self::RemoveDep), _ => None,
        }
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

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BoardPending { pub action: String }

struct PendingRequest { id: String, action: BoardChangeAction, value: String, status: String, updated_at: String }

fn pending_request(db: &Connection, project_id: &str, work_order_id: &str) -> Result<Option<PendingRequest>, String> {
    let row: Option<(String, String, String, String, String, String)> = db.query_row(
        "SELECT substr(a.instance_key, 7), json_extract(a.content, '$.action'),
         COALESCE(json_extract(a.content, '$.value'), ''), json_extract(a.content, '$.caller'),
         w.status, COALESCE(w.last_updated_at, w.updated_at, w.created_at, '')
         FROM business_work_order_artifacts a JOIN business_work_orders w ON w.work_order_id = a.work_order_id
         WHERE a.work_order_id = ?1 AND w.project_id = ?2 AND a.kind = 'operator_decision'
         AND a.instance_key LIKE 'board:%' AND json_extract(a.content, '$._board_event_sent') = 0
         AND json_type(a.content, '$._board_event') = 'object' LIMIT 1",
        params![work_order_id, project_id],
        |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?, row.get(5)?)),
    ).optional().map_err(|error| format!("Board could not read pending event: {error}"))?;
    row.map(|(id, action, value, caller, status, updated_at)| {
        if caller != "Dream Command operator" { return Err("Pending Board request belongs to another caller.".into()); }
        let action = BoardChangeAction::from_cli(&action).ok_or("Pending Board request has an unknown action.")?;
        Ok(PendingRequest { id, action, value, status, updated_at })
    }).transpose()
}

fn ensure_no_pending(db: &Connection, project_id: &str, work_order_id: &str) -> Result<(), String> {
    if pending_request(db, project_id, work_order_id)?.is_some() {
        return Err("A previous Board event is pending. Retry its publication before making another edit.".into());
    }
    Ok(())
}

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
        BoardTransition::CloseWithReason if matches!(status.as_str(), "closed" | "cancelled" | "deleted") => {
            Err("A completed or retired work order cannot be closed again.".into())
        }
        BoardTransition::CloseWithReason if request.reason.as_ref().is_none_or(|reason| reason.trim().is_empty()) => {
            Err("Write why you are closing this work order now.".into())
        }
        _ => Ok(status),
    }
}

fn validate_transition(db: &Connection, request: &BoardTransitionRequest) -> Result<(), String> {
    validate(db, request)?;
    ensure_no_pending(db, &request.project_id, &request.work_order_id)
}

fn event_read_back(db_path: &Path, request: &BoardTransitionRequest, token: &str) -> Result<bool, String> {
    let db = open_db_at(db_path)?;
    let (status, _) = current(&db, request)?;
    let expected = match request.action { BoardTransition::ReadyForReview => "in_review", BoardTransition::CloseWithReason => "closed" };
    if status != expected { return Ok(false); }
    let marker = format!("%{token}%");
    let found = match request.action {
        BoardTransition::ReadyForReview => db.query_row(
            "SELECT 1 FROM business_canonical_events WHERE project_id = ?1 AND work_order_id = ?2
             AND event_type = 'work_order.review_requested' AND json_extract(payload, '$.note') LIKE ?3 LIMIT 1",
            params![request.project_id, request.work_order_id, marker], |row| row.get::<_, i64>(0),
        ).optional(),
        BoardTransition::CloseWithReason => db.query_row(
            "SELECT 1 FROM business_work_order_artifacts WHERE work_order_id = ?1 AND kind = 'operator_decision'
             AND instance_key = 'close' AND content LIKE ?2 LIMIT 1",
            params![request.work_order_id, marker], |row| row.get::<_, i64>(0),
        ).optional(),
    }.map_err(|e| format!("Board could not confirm Dream Studio's write: {e}"))?;
    Ok(found.is_some())
}

fn governed_read_back(db_path: &Path, request: &BoardChangeRequest, token: &str) -> Result<Option<BoardChangeResult>, String> {
    let db = open_db_at(db_path)?;
    governed_read_back_conn(&db, request, token)
}

fn governed_read_back_conn(db: &Connection, request: &BoardChangeRequest, token: &str) -> Result<Option<BoardChangeResult>, String> {
    let instance_key = format!("board:{token}");
    let row: Option<(String, String)> = db.query_row(
        "SELECT json_extract(a.content, '$.status'), json_extract(a.content, '$.updated_at')
         FROM business_work_order_artifacts a
         JOIN business_work_orders w ON w.work_order_id = a.work_order_id
         WHERE a.work_order_id = ?1 AND a.kind = 'operator_decision' AND a.instance_key = ?2
         AND w.project_id = ?3 AND w.status = json_extract(a.content, '$.status')
         AND COALESCE(w.last_updated_at, w.updated_at, w.created_at, '') = json_extract(a.content, '$.updated_at')
         AND json_extract(a.content, '$.action') = ?4 AND json_extract(a.content, '$.caller') = 'Dream Command operator'
         AND json_extract(a.content, '$._board_event_sent') = 1",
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
    ensure_no_pending(&db, &request.project_id, &request.work_order_id)?;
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

fn recover_with(
    db_path: &Path,
    project_id: String,
    work_order_id: String,
    replay: impl FnOnce(&[String]) -> Result<(), String>,
) -> Result<BoardChangeResult, String> {
    let db = open_db_at(db_path)?;
    let scope = BoardTransitionRequest { project_id: project_id.clone(), work_order_id: work_order_id.clone(),
        expected_status: String::new(), expected_updated_at: String::new(), action: BoardTransition::ReadyForReview, reason: None };
    current(&db, &scope)?;
    let pending = pending_request(&db, &project_id, &work_order_id)?
        .ok_or("No pending Board event exists for this work order.")?;
    drop(db);
    let request = BoardChangeRequest { project_id, work_order_id, expected_status: pending.status,
        expected_updated_at: pending.updated_at, action: pending.action, value: pending.value };
    replay(&governed_args(&request, &pending.id))?;
    governed_read_back(db_path, &request, &pending.id)?
        .ok_or("Dream Studio did not confirm publication of the pending Board event.".into())
}

fn replay_native(ds: &DreamStudio, args: &[String]) -> Result<(), String> {
    run_existing_request(ds, args).map_err(|error| error.to_string())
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
    validate_transition(&db, &request)?;
    drop(db);

    let reason = request.reason.as_deref().unwrap_or("").trim();
    let limits = Limits { read_back_wait: Duration::from_secs(10), ..Limits::default() };
    write_confirmed(ds, &limits, |token| match request.action {
        BoardTransition::ReadyForReview => vec![
            "work-order".into(), "review".into(), request.work_order_id.clone(), "--note".into(),
            format!("Dream Command Board request {}", token.as_str()),
        ],
        BoardTransition::CloseWithReason => vec![
            "work-order".into(), "close".into(), request.work_order_id.clone(), "--message".into(),
            format!("{reason}\n\nDream Command Board request {}", token.as_str()),
        ],
    }, |token| event_read_back(db_path, &request, token.as_str()))
        .map_err(|error| {
            let message = error.to_string();
            if request.action == BoardTransition::CloseWithReason && message.contains("unrecognized arguments: --message") {
                "The installed Dream Studio does not support reasoned operator close yet. Update Dream Studio, then retry.".into()
            } else { message }
        })?;
    Ok(BoardTransitionResult { status: match request.action { BoardTransition::ReadyForReview => "in_review", BoardTransition::CloseWithReason => "closed" }.into() })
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
pub async fn board_pending(project_id: String, work_order_id: String) -> Result<Option<BoardPending>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let db = open_db_at(&dream_studio_db_path()?)?;
        let scope = BoardTransitionRequest { project_id: project_id.clone(), work_order_id: work_order_id.clone(),
            expected_status: String::new(), expected_updated_at: String::new(), action: BoardTransition::ReadyForReview, reason: None };
        current(&db, &scope)?;
        Ok(pending_request(&db, &project_id, &work_order_id)?
            .map(|pending| BoardPending { action: pending.action.cli_name().into() }))
    }).await.map_err(|error| format!("Board pending read did not finish: {error}"))?
}

#[tauri::command]
pub async fn board_recover(project_id: String, work_order_id: String) -> Result<BoardChangeResult, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let ds = DreamStudio::locate().map_err(|error| error.to_string())?;
        recover_with(&dream_studio_db_path()?, project_id, work_order_id, |args| replay_native(&ds, args))
    }).await.map_err(|error| format!("Board recovery did not finish: {error}"))?
}

#[tauri::command]
pub async fn board_capabilities() -> Result<BoardCapabilities, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let ds = DreamStudio::locate().map_err(|error| error.to_string())?;
        let supported = supports_flag(&ds, &["work-order", "close", "--help"], "--message").map_err(|error| error.to_string())?;
        let board = supports_flag(&ds, &["work-order", "--help"], "board-change").map_err(|error| error.to_string())?;
        Ok(BoardCapabilities { reasoned_close: supported, governed_board_changes: board })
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
        let mut move_it = request(BoardTransition::CloseWithReason);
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

    #[test]
    fn governed_readback_requires_the_saved_request_and_published_event() {
        let db = db();
        db.execute_batch("CREATE TABLE business_work_order_artifacts (work_order_id TEXT, kind TEXT, instance_key TEXT, content TEXT);
            UPDATE business_work_orders SET status = 'blocked', last_updated_at = 'next' WHERE work_order_id = 'w1';").unwrap();
        let request = BoardChangeRequest { project_id: "p1".into(), work_order_id: "w1".into(),
            expected_status: "in_progress".into(), expected_updated_at: "new".into(),
            action: BoardChangeAction::Block, value: "waiting".into() };
        assert!(governed_read_back_conn(&db, &request, "saved-id").unwrap().is_none());
        db.execute("INSERT INTO business_work_order_artifacts VALUES (?1, 'operator_decision', ?2, ?3)",
            params!["w1", "board:saved-id", r#"{"project_id":"p1","action":"block","caller":"Dream Command operator","value":"waiting","status":"blocked","updated_at":"next","_board_event":{"event_id":"event-1"},"_board_event_sent":false}"#]).unwrap();
        assert!(governed_read_back_conn(&db, &request, "saved-id").unwrap().is_none());
        let pending = pending_request(&db, "p1", "w1").unwrap().unwrap();
        assert_eq!(pending.id, "saved-id");
        assert_eq!(pending.action.cli_name(), "block");
        assert!(pending_request(&db, "other-project", "w1").unwrap().is_none());
        db.execute("UPDATE business_work_order_artifacts SET content = json_set(content, '$._board_event_sent', json('true')) WHERE instance_key = 'board:saved-id'", []).unwrap();
        assert!(pending_request(&db, "p1", "w1").unwrap().is_none());
        let confirmed = governed_read_back_conn(&db, &request, "saved-id").unwrap().unwrap();
        assert_eq!(confirmed.status, "blocked");
        assert_eq!(confirmed.updated_at, "next");
        db.execute("UPDATE business_work_orders SET last_updated_at = 'later' WHERE work_order_id = 'w1'", []).unwrap();
        assert!(governed_read_back_conn(&db, &request, "saved-id").unwrap().is_none());
    }

    #[test]
    fn governed_readback_opens_authority_and_confirms_the_published_marker() {
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let path = std::env::temp_dir().join(format!("dc-board-readback-{}-{stamp}.db", std::process::id()));
        let db = Connection::open(&path).unwrap();
        db.execute_batch("CREATE TABLE business_work_orders (work_order_id TEXT, project_id TEXT, status TEXT, last_updated_at TEXT, updated_at TEXT, created_at TEXT);
            CREATE TABLE business_work_order_artifacts (work_order_id TEXT, kind TEXT, instance_key TEXT, content TEXT);
            INSERT INTO business_work_orders VALUES ('w1', 'p1', 'blocked', 'next', 'old', 'old');
            INSERT INTO business_work_order_artifacts VALUES ('w1', 'operator_decision', 'board:saved-id',
              '{\"action\":\"block\",\"caller\":\"Dream Command operator\",\"status\":\"blocked\",\"updated_at\":\"next\",\"_board_event_sent\":true}');").unwrap();
        drop(db);
        let request = BoardChangeRequest { project_id: "p1".into(), work_order_id: "w1".into(),
            expected_status: "in_progress".into(), expected_updated_at: "old".into(),
            action: BoardChangeAction::Block, value: "waiting".into() };
        let result = governed_read_back(&path, &request, "saved-id").unwrap().unwrap();
        assert_eq!((result.status.as_str(), result.updated_at.as_str()), ("blocked", "next"));
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn reasoned_close_waits_for_a_prior_board_event() {
        let db = db();
        db.execute_batch("CREATE TABLE business_work_order_artifacts (work_order_id TEXT, kind TEXT, instance_key TEXT, content TEXT);
            INSERT INTO business_work_order_artifacts VALUES ('w1', 'operator_decision', 'board:saved-id',
              '{\"action\":\"block\",\"caller\":\"Dream Command operator\",\"value\":\"waiting\",\"_board_event\":{\"event_id\":\"event-1\"},\"_board_event_sent\":false}');").unwrap();
        let mut close = request(BoardTransition::CloseWithReason);
        close.reason = Some("Superseded".into());
        assert!(validate_transition(&db, &close).unwrap_err().contains("pending"));
        db.execute("UPDATE business_work_order_artifacts SET content = json_set(content, '$._board_event_sent', json('true'))", []).unwrap();
        assert!(validate_transition(&db, &close).is_ok());
    }

    #[test]
    fn recovery_replays_the_saved_request_before_confirming_publication() {
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let path = std::env::temp_dir().join(format!("dc-board-recovery-{}-{stamp}.db", std::process::id()));
        let db = Connection::open(&path).unwrap();
        db.execute_batch("CREATE TABLE business_work_orders (work_order_id TEXT, project_id TEXT, status TEXT, last_updated_at TEXT, updated_at TEXT, created_at TEXT);
            CREATE TABLE business_work_order_artifacts (work_order_id TEXT, kind TEXT, instance_key TEXT, content TEXT);
            INSERT INTO business_work_orders VALUES ('w1', 'p1', 'blocked', 'next', 'old', 'old');
            INSERT INTO business_work_order_artifacts VALUES ('w1', 'operator_decision', 'board:saved-id',
              '{\"action\":\"block\",\"caller\":\"Dream Command operator\",\"value\":\"waiting\",\"status\":\"blocked\",\"updated_at\":\"next\",\"_board_event\":{\"event_id\":\"event-1\"},\"_board_event_sent\":false}');").unwrap();
        drop(db);

        let no_publication = recover_with(&path, "p1".into(), "w1".into(), |_| Ok(())).unwrap_err();
        assert!(no_publication.contains("did not confirm publication"));

        let replayed = std::cell::Cell::new(false);
        let result = recover_with(&path, "p1".into(), "w1".into(), |args| {
            assert_eq!(args.iter().position(|arg| arg == "--request-id").map(|index| args[index + 1].as_str()), Some("saved-id"));
            assert_eq!(args.iter().position(|arg| arg == "--project").map(|index| args[index + 1].as_str()), Some("p1"));
            let db = Connection::open(&path).map_err(|error| error.to_string())?;
            db.execute("UPDATE business_work_order_artifacts SET content = json_set(content, '$._board_event_sent', json('true')) WHERE instance_key = 'board:saved-id'", [])
                .map_err(|error| error.to_string())?;
            replayed.set(true);
            Ok(())
        }).unwrap();
        assert!(replayed.get());
        assert_eq!((result.status.as_str(), result.updated_at.as_str()), ("blocked", "next"));
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn native_replay_sends_the_saved_request_to_the_installed_cli() {
        let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("dc-board-native-{}-{stamp}", std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let source = dir.join("standin.rs");
        let program = dir.join(if cfg!(windows) { "ds.exe" } else { "ds" });
        let record = dir.join("argv.txt");
        std::fs::write(&source, r#"fn main() {
            let mut args = std::env::args().skip(1);
            assert_eq!(args.next().as_deref(), Some("--home"));
            let record = args.next().expect("home argument");
            std::fs::write(record, args.collect::<Vec<_>>().join("\n")).expect("record arguments");
        }"#).unwrap();
        let built = std::process::Command::new("rustc").args(["--edition", "2021"])
            .arg(&source).arg("-o").arg(&program).output().expect("compile stand-in CLI");
        assert!(built.status.success(), "stand-in CLI failed to compile: {}", String::from_utf8_lossy(&built.stderr));
        let ds = DreamStudio::with_program(record.clone(), program.clone()).unwrap();
        let request = BoardChangeRequest { project_id: "p1".into(), work_order_id: "w1".into(),
            expected_status: "blocked".into(), expected_updated_at: "next".into(),
            action: BoardChangeAction::Block, value: "waiting".into() };
        replay_native(&ds, &governed_args(&request, "saved-id")).unwrap();
        let seen = std::fs::read_to_string(&record).unwrap();
        assert!(seen.contains("--request-id\nsaved-id"));
        assert!(seen.contains("--project\np1"));
        for entry in std::fs::read_dir(&dir).unwrap() {
            std::fs::remove_file(entry.unwrap().path()).unwrap();
        }
        std::fs::remove_dir(dir).unwrap();
    }
}
