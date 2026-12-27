use serde::Serialize;
use super::db::{now_epoch_secs, open_db};
use crate::cli_signin::{claude_status, codex_status, CliStatus};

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
    tauri::async_runtime::spawn_blocking(|| build_status_with(&open_db()?, now_epoch_secs(), &mut real_cli_status))
        .await
        .map_err(|e| format!("reading status did not finish: {e}"))?
}

/// The status as the role alone gives it: no CLI is asked, so an adapter that is a CLI stays unknown. The app uses `build_status_with`.
pub fn build_status(db: &rusqlite::Connection, now_epoch: i64) -> Result<StatusResponse, String> {
    build_status_with(db, now_epoch, &mut |_| CliStatus::Unavailable)
}

/// The status with each CLI's own sign-in check (`cli` is "claude" or "codex") settling the state of the adapter that is that CLI.
pub fn build_status_with(db: &rusqlite::Connection, now_epoch: i64, cli_status: &mut dyn FnMut(&str) -> CliStatus) -> Result<StatusResponse, String> {
    let adapters = load_adapters(db, cli_status)?;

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
    tauri::async_runtime::spawn_blocking(|| load_adapters(&open_db()?, &mut real_cli_status))
        .await
        .map_err(|e| format!("reading adapters did not finish: {e}"))?
}

/// Asks the installed CLI whether it is signed in. Takes seconds at worst, so it runs off the window's thread.
fn real_cli_status(cli: &str) -> CliStatus {
    match cli {
        "claude" => claude_status(&crate::supervisor::claude::launch::ClaudeOptions::default().program),
        _ => codex_status(&crate::supervisor::codex::launch::CodexOptions::default().program),
    }
}

fn load_adapters(db: &rusqlite::Connection, cli_status: &mut dyn FnMut(&str) -> CliStatus) -> Result<Vec<AdapterStatus>, String> {
    let mut stmt = db
        .prepare(
            "SELECT adapter_id, adapter_name, adapter_type, authority_role
             FROM adapter_authority_profiles
             ORDER BY adapter_name",
        )
        .map_err(|e| e.to_string())?;

    // each CLI is asked at most once per read: a sign-in check can take seconds
    let mut claude: Option<CliStatus> = None;
    let mut codex: Option<CliStatus> = None;
    let rows = stmt
        .query_map([], |row| {
            let id = row.get::<_, String>(0)?;
            let name = row.get::<_, String>(1)?;
            let role = row.get::<_, String>(3).unwrap_or_default();
            let state = adapter_state(&format!("{id} {name}"), &role, |cli| match cli {
                "claude" => *claude.get_or_insert_with(|| cli_status("claude")),
                _ => *codex.get_or_insert_with(|| cli_status("codex")),
            });
            Ok(AdapterStatus {
                id,
                name,
                state,
                scope: row.get::<_, String>(2)?,
                note: row.get::<_, String>(3)?,
            })
        })
        .map_err(|e| e.to_string())?;

    rows.map(|r| r.map_err(|e| e.to_string())).collect()
}

/// The state the role alone gives: offline for a disabled role, otherwise unknown. `adapter_state` adds what a CLI's own check says.
pub fn adapter_state_from_role(role: &str) -> String {
    if role.contains("disabled") { "offline" } else { "unknown" }.to_string()
}

/// `authority_role` says what an adapter is for (projection, executor, reviewer...), not whether it is running. A disabled role
/// is offline. An adapter that is the Claude or Codex CLI takes its state from that CLI's own sign-in check (`probe` is given
/// "claude" or "codex"): signed in is online, signed out is degraded, not installed is offline. Anything else stays unknown.
pub fn adapter_state(label: &str, role: &str, mut probe: impl FnMut(&str) -> CliStatus) -> String {
    if role.contains("disabled") {
        return adapter_state_from_role(role);
    }
    let label = label.to_lowercase();
    let cli = if label.contains("claude") { "claude" } else if label.contains("codex") { "codex" } else { return "unknown".to_string() };
    match probe(cli) {
        CliStatus::SignedIn => "online",
        CliStatus::SignedOut => "degraded",
        CliStatus::Missing => "offline",
        CliStatus::TimedOut | CliStatus::Unavailable => "unknown",
    }
    .to_string()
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

#[cfg(test)]
mod adapter_state_tests {
    use super::*;

    #[test]
    fn a_claude_or_codex_adapter_reports_its_cli_and_anything_else_stays_unknown() {
        assert_eq!(adapter_state("claude-code Claude Code", "executor", |_| CliStatus::SignedIn), "online");
        assert_eq!(adapter_state("codex Codex", "executor", |_| CliStatus::SignedOut), "degraded");
        assert_eq!(adapter_state("codex Codex", "executor", |_| CliStatus::Missing), "offline");
        assert_eq!(adapter_state("claude Claude", "executor", |_| CliStatus::TimedOut), "unknown");
        assert_eq!(adapter_state("gemini Gemini", "executor", |_| panic!("no CLI is asked for an adapter this app does not run")), "unknown");
        assert_eq!(adapter_state("claude Claude", "disabled", |_| panic!("a disabled adapter is not probed")), "offline");
    }
}
