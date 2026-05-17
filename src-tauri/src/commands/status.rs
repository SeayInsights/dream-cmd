use serde::Serialize;
use super::db::open_db;

#[derive(Serialize)]
pub struct Authority {
    pub canonical_source: String,
    pub projection: String,
    pub mode: String,
    pub mutation_policy: Vec<String>,
}

#[derive(Serialize)]
pub struct Operator {
    pub environment_name: String,
    pub active_frame: String,
    pub data_mode: String,
}

#[derive(Serialize, Clone)]
pub struct AdapterStatus {
    pub id: String,
    pub name: String,
    pub state: String,
    pub scope: String,
    pub note: String,
}

#[derive(Serialize)]
pub struct StatusResponse {
    pub route: String,
    pub generated_at: String,
    pub authority: Authority,
    pub operator: Operator,
    pub adapters: Vec<AdapterStatus>,
    pub db_path: String,
}

#[tauri::command]
pub fn get_status() -> Result<StatusResponse, String> {
    let db = open_db()?;
    let adapters = load_adapters(&db)?;
    let db_path = super::db::dream_studio_db_path()
        .map(|p| p.display().to_string())
        .unwrap_or_default();

    Ok(StatusResponse {
        route: "/api/dream-command/status".to_string(),
        generated_at: chrono_now(),
        authority: Authority {
            canonical_source: "Dream Studio".to_string(),
            projection: "Dream Command".to_string(),
            mode: "read_only".to_string(),
            mutation_policy: vec![
                "No writes to Dream Studio SQLite from Dream Command".to_string(),
                "All mutations routed through ds CLI or adapter hooks".to_string(),
            ],
        },
        operator: Operator {
            environment_name: "local".to_string(),
            active_frame: "Observe".to_string(),
            data_mode: "api".to_string(),
        },
        adapters,
        db_path,
    })
}

#[tauri::command]
pub fn get_adapters() -> Result<Vec<AdapterStatus>, String> {
    let db = open_db()?;
    load_adapters(&db)
}

fn load_adapters(db: &rusqlite::Connection) -> Result<Vec<AdapterStatus>, String> {
    let mut stmt = db
        .prepare(
            "SELECT adapter_id, adapter_name, adapter_type, authority_role
             FROM adapter_authority_profiles
             ORDER BY adapter_name",
        )
        .map_err(|e| e.to_string())?;

    let rows = stmt
        .query_map([], |row| {
            Ok(AdapterStatus {
                id: row.get::<_, String>(0)?,
                name: row.get::<_, String>(1)?,
                state: adapter_state_from_role(&row.get::<_, String>(3).unwrap_or_default()),
                scope: row.get::<_, String>(2)?,
                note: row.get::<_, String>(3)?,
            })
        })
        .map_err(|e| e.to_string())?;

    rows.map(|r| r.map_err(|e| e.to_string())).collect()
}

fn adapter_state_from_role(role: &str) -> String {
    match role {
        r if r.contains("primary") => "online",
        r if r.contains("secondary") => "online",
        r if r.contains("disabled") => "offline",
        _ => "online",
    }
    .to_string()
}

fn chrono_now() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("{secs}")
}
