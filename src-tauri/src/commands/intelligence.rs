use serde::Serialize;
use super::db::{now_epoch_secs, open_db};

#[derive(Serialize)]
pub struct Capability {
    pub id: String,
    pub name: String,
    pub frame: String,
    pub status: String,
    pub summary: String,
}

#[derive(Serialize)]
pub struct CapabilitiesResponse {
    pub route: String,
    pub capabilities: Vec<Capability>,
}

/// Marks a freshness signal that is about everything rather than one project.
pub const GLOBAL_SCOPE: &str = "*";

#[derive(Serialize)]
pub struct FreshnessSignal {
    pub id: String,
    pub label: String,
    pub state: String,
    pub age: String,
    pub source: String,
    /// The project this signal is about, or GLOBAL_SCOPE for a signal about everything. A signal
    /// with any other empty or unknown project belongs to no room and is shown in none.
    pub project_id: String,
}

#[derive(Serialize)]
pub struct FreshnessResponse {
    pub route: String,
    pub freshness: Vec<FreshnessSignal>,
}

#[derive(Serialize)]
pub struct EvidenceItem {
    pub id: String,
    pub title: String,
    pub project_id: String,
    pub kind: String,
    pub status: String,
    pub summary: String,
    pub captured_at: String,
}

#[derive(Serialize)]
pub struct EvidenceResponse {
    pub route: String,
    pub evidence: Vec<EvidenceItem>,
}

#[derive(Serialize)]
pub struct ContractAtlasNode {
    pub id: String,
    pub label: String,
    pub kind: String,
    pub state: String,
}

#[derive(Serialize)]
pub struct ContractAtlasEdge {
    pub from: String,
    pub to: String,
    pub label: String,
}

#[derive(Serialize)]
pub struct ContractAtlasResponse {
    pub route: String,
    pub nodes: Vec<ContractAtlasNode>,
    pub edges: Vec<ContractAtlasEdge>,
}

#[tauri::command]
pub async fn get_capabilities() -> Result<CapabilitiesResponse, String> {
    tauri::async_runtime::spawn_blocking(|| list_capabilities(&open_db()?))
        .await
        .map_err(|e| format!("reading capabilities did not finish: {e}"))?
}

/// Capabilities would be the registered skills, but Dream Studio's database has no skills table
/// (it was dropped), and guessing a schema for one is how this bridge once queried tables that
/// did not exist. So this reports one clearly labelled placeholder until a real source exists.
pub fn list_capabilities(_db: &rusqlite::Connection) -> Result<CapabilitiesResponse, String> {
    Ok(CapabilitiesResponse {
        route: "/api/dream-command/capabilities".to_string(),
        capabilities: vec![
            Capability {
                id: "approval-gate".to_string(),
                name: "Approval gate & audit log".to_string(),
                frame: "Enforce".to_string(),
                status: "active".to_string(),
                summary: "Permission requests map to approval_requested / approval_decided events with per-agent profiles and tool overrides.".to_string(),
            },
            Capability {
                id: "backend-gate-limits".to_string(),
                name: "Provider gate coverage".to_string(),
                frame: "Enforce".to_string(),
                status: "partial".to_string(),
                summary: "Claude (AskHost hook + stdio), Codex (app-server approvals; safe reads self-approved), Grok (ACP), and Antigravity (ACP).".to_string(),
            },
            Capability {
                id: "skills-registry".to_string(),
                name: "Skills registry".to_string(),
                frame: "Observe".to_string(),
                status: "placeholder".to_string(),
                summary: "Not available yet: Dream Studio's database has no skills table to read capabilities from.".to_string(),
            },
        ],
    })
}

#[tauri::command]
pub async fn get_freshness() -> Result<FreshnessResponse, String> {
    tauri::async_runtime::spawn_blocking(|| list_freshness(&open_db()?, now_epoch_secs()))
        .await
        .map_err(|e| format!("reading freshness did not finish: {e}"))?
}

/// Freshness signals from sources that exist in Dream Studio today: the latest session
/// handoff (aged from its timestamp) and the size of the gotcha registry.
pub fn list_freshness(db: &rusqlite::Connection, now_epoch: i64) -> Result<FreshnessResponse, String> {
    let mut signals: Vec<FreshnessSignal> = Vec::new();

    // One signal per project: its own newest handoff, aged from its own timestamp. A single global
    // newest handoff made a quiet project look fresh because another project had just written one.
    let mut stmt = db
        .prepare(
            "SELECT pid, created_at FROM (
                 SELECT COALESCE(project_id, '') AS pid, created_at,
                        ROW_NUMBER() OVER (
                            PARTITION BY COALESCE(project_id, '') ORDER BY julianday(created_at) DESC
                        ) AS rn
                 FROM raw_handoffs
                 WHERE created_at IS NOT NULL AND COALESCE(project_id, '') != ''
             )
             WHERE rn = 1
             ORDER BY julianday(created_at) DESC, pid",
        )
        .map_err(|e| e.to_string())?;
    let handoffs = stmt
        .query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    for (project_id, created_at) in handoffs {
        signals.push(FreshnessSignal {
            id: format!("last-handoff:{project_id}"),
            label: "Last session handoff".to_string(),
            state: freshness_state_at(&created_at, now_epoch),
            age: created_at,
            source: "raw_handoffs".to_string(),
            project_id,
        });
    }

    let gotchas: i64 = db
        .query_row("SELECT COUNT(*) FROM reg_gotchas", [], |row| row.get(0))
        .map_err(|e| e.to_string())?;
    signals.push(FreshnessSignal {
        id: "gotcha-count".to_string(),
        label: format!("{gotchas} gotchas in memory"),
        state: "unknown".to_string(), // a row count has no age, so it must not read as fresh
        age: String::new(),
        source: "reg_gotchas".to_string(),
        project_id: GLOBAL_SCOPE.to_string(),
    });

    Ok(FreshnessResponse {
        route: "/api/dream-command/intelligence-freshness".to_string(),
        freshness: signals,
    })
}

#[tauri::command]
pub async fn get_evidence() -> Result<EvidenceResponse, String> {
    tauri::async_runtime::spawn_blocking(|| list_evidence(&open_db()?))
        .await
        .map_err(|e| format!("reading evidence did not finish: {e}"))?
}

/// The three most recent session handoffs per project (a global newest-ten left most projects with
/// none). Dream Studio has no audit_runs table, so handoffs are the only evidence source.
pub fn list_evidence(db: &rusqlite::Connection) -> Result<EvidenceResponse, String> {
    let mut stmt = db
        .prepare(
            "SELECT CAST(id AS TEXT), COALESCE(project_id, ''), topic, next_action, created_at
             FROM (
                 SELECT *, ROW_NUMBER() OVER (
                     PARTITION BY COALESCE(project_id, '') ORDER BY julianday(created_at) DESC
                 ) AS rn
                 FROM raw_handoffs
             )
             WHERE rn <= 3
             ORDER BY julianday(created_at) DESC
             LIMIT 200",
        )
        .map_err(|e| e.to_string())?;

    let evidence = stmt
        .query_map([], |row| {
            Ok(EvidenceItem {
                id: row.get(0)?,
                project_id: row.get::<_, Option<String>>(1)?.unwrap_or_default(),
                title: row.get::<_, Option<String>>(2)?.unwrap_or_else(|| "Session handoff".to_string()),
                kind: "handoff".to_string(),
                status: "available".to_string(),
                summary: row.get::<_, Option<String>>(3)?.unwrap_or_default(),
                captured_at: row.get::<_, Option<String>>(4)?.unwrap_or_default(),
            })
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;

    Ok(EvidenceResponse {
        route: "/api/dream-command/evidence".to_string(),
        evidence,
    })
}

#[tauri::command]
pub async fn get_contract_atlas() -> Result<ContractAtlasResponse, String> {
    tauri::async_runtime::spawn_blocking(|| build_contract_atlas(&open_db()?))
        .await
        .map_err(|e| format!("reading contract atlas did not finish: {e}"))?
}

pub fn build_contract_atlas(db: &rusqlite::Connection) -> Result<ContractAtlasResponse, String> {
    let mut nodes: Vec<ContractAtlasNode> = Vec::new();
    let mut edges: Vec<ContractAtlasEdge> = Vec::new();

    // Dream Studio as the authority node
    nodes.push(ContractAtlasNode {
        id: "dream-studio".to_string(),
        label: "Dream Studio".to_string(),
        kind: "authority".to_string(),
        state: "canonical".to_string(),
    });

    // Dream Command as operator surface
    nodes.push(ContractAtlasNode {
        id: "dream-command".to_string(),
        label: "Dream Command".to_string(),
        kind: "operator_surface".to_string(),
        state: "projected".to_string(),
    });
    edges.push(ContractAtlasEdge {
        from: "dream-studio".to_string(),
        to: "dream-command".to_string(),
        label: "projects to".to_string(),
    });

    // Adapters as adapter nodes
    let mut stmt = db
        .prepare("SELECT adapter_id, adapter_name, authority_role FROM adapter_authority_profiles ORDER BY adapter_name")
        .map_err(|e| e.to_string())?;
    let adapters = stmt
        .query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?, row.get::<_, String>(2)?)))
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    for (id, name, role) in adapters {
        nodes.push(ContractAtlasNode {
            id: id.clone(),
            label: name,
            kind: "adapter".to_string(),
            // Only an adapter whose authority role is projection is a projected adapter.
            state: if role == "projection" { "projected" } else { "placeholder" }.to_string(),
        });
        edges.push(ContractAtlasEdge {
            from: "dream-studio".to_string(),
            to: id,
            label: role,
        });
    }

    Ok(ContractAtlasResponse {
        route: "/api/dream-command/contract-atlas".to_string(),
        nodes,
        edges,
    })
}

/// Freshness from a timestamp's age: fresh within 7 days, watch within 30, stale beyond.
/// Accepts "YYYY-MM-DD HH:MM:SS" or ISO "YYYY-MM-DDTHH:MM:SS", optionally with fractional
/// seconds or an offset; the time is read as UTC and any offset is ignored.
pub fn freshness_state_at(timestamp: &str, now_epoch: i64) -> String {
    let Some(then) = parse_epoch_secs(timestamp) else {
        return "unknown".to_string();
    };
    let age_days = (now_epoch - then) as f64 / 86_400.0;
    if age_days <= 7.0 {
        "fresh"
    } else if age_days <= 30.0 {
        "watch"
    } else {
        "stale"
    }
    .to_string()
}

pub fn parse_epoch_secs(timestamp: &str) -> Option<i64> {
    let t = timestamp.trim();
    if t.len() < 19 || !t.is_char_boundary(19) {
        return None;
    }
    let head = &t[..19];
    let b = head.as_bytes();
    if b[4] != b'-' || b[7] != b'-' || !(b[10] == b' ' || b[10] == b'T') || b[13] != b':' || b[16] != b':' {
        return None;
    }
    let num = |a: usize, z: usize| head[a..z].parse::<i64>().ok();
    let (y, m, d, hh, mm, ss) = (num(0, 4)?, num(5, 7)?, num(8, 10)?, num(11, 13)?, num(14, 16)?, num(17, 19)?);
    if !(1..=12).contains(&m) || d < 1 || d > days_in_month(y, m) || hh > 23 || mm > 59 || ss > 60 {
        return None;
    }
    // Days from civil date (Howard Hinnant's algorithm).
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400 + hh * 3_600 + mm * 60 + ss)
}

fn days_in_month(year: i64, month: i64) -> i64 {
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        _ => 28,
    }
}
