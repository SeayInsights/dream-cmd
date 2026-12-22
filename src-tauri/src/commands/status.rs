use serde::Serialize;
use super::db::{now_epoch_secs, open_db};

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
}

#[tauri::command]
pub async fn get_status() -> Result<StatusResponse, String> {
    tauri::async_runtime::spawn_blocking(|| build_status(&open_db()?, now_epoch_secs()))
        .await
        .map_err(|e| format!("reading status did not finish: {e}"))?
}

pub fn build_status(db: &rusqlite::Connection, now_epoch: i64) -> Result<StatusResponse, String> {
    let adapters = load_adapters(db)?;

    Ok(StatusResponse {
        route: "/api/dream-command/status".to_string(),
        generated_at: iso_utc(now_epoch),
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
            data_mode: "tauri".to_string(),
        },
        adapters,
    })
}

#[tauri::command]
pub async fn get_adapters() -> Result<Vec<AdapterStatus>, String> {
    tauri::async_runtime::spawn_blocking(|| load_adapters(&open_db()?))
        .await
        .map_err(|e| format!("reading adapters did not finish: {e}"))?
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

/// `authority_role` says what an adapter is for (projection, executor, reviewer...), not whether
/// it is running, so the state stays "unknown" until installed CLIs can be detected.
pub fn adapter_state_from_role(role: &str) -> String {
    if role.contains("disabled") { "offline" } else { "unknown" }.to_string()
}

/// Seconds since the Unix epoch as an ISO-8601 UTC timestamp, for example `2026-10-19T12:00:00Z`.
pub fn iso_utc(epoch_secs: i64) -> String {
    let days = epoch_secs.div_euclid(86_400);
    let rem = epoch_secs.rem_euclid(86_400);
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3_600,
        (rem % 3_600) / 60,
        rem % 60
    )
}
