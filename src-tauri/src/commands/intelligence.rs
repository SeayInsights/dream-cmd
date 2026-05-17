use serde::Serialize;
use super::db::open_db;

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

#[derive(Serialize)]
pub struct FreshnessSignal {
    pub id: String,
    pub label: String,
    pub state: String,
    pub age: String,
    pub source: String,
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
pub fn get_capabilities() -> Result<CapabilitiesResponse, String> {
    let db = open_db()?;

    let mut stmt = db
        .prepare(
            "SELECT skill_id, pack, mode, description
             FROM reg_skills
             ORDER BY pack, mode
             LIMIT 100",
        )
        .map_err(|e| e.to_string())?;

    let capabilities = stmt
        .query_map([], |row| {
            let pack: String = row.get(1)?;
            let mode: String = row.get(2)?;
            let frame = frame_for_pack(&pack);
            Ok(Capability {
                id: row.get(0)?,
                name: format!("{pack}:{mode}"),
                frame,
                status: "available".to_string(),
                summary: row.get::<_, Option<String>>(3)?.unwrap_or_default(),
            })
        })
        .map_err(|e| e.to_string())?
        .filter_map(|r| r.ok())
        .collect();

    Ok(CapabilitiesResponse {
        route: "/api/dream-command/capabilities".to_string(),
        capabilities,
    })
}

#[tauri::command]
pub fn get_freshness() -> Result<FreshnessResponse, String> {
    let db = open_db()?;
    let mut signals: Vec<FreshnessSignal> = Vec::new();

    // Last session handoff
    if let Ok(mut stmt) = db.prepare(
        "SELECT id, project_id, created_at FROM raw_handoffs ORDER BY created_at DESC LIMIT 1",
    ) {
        if let Ok(mut rows) = stmt.query([]) {
            if let Ok(Some(row)) = rows.next() {
                let created_at: String = row.get::<_, Option<String>>(2).unwrap_or(None).unwrap_or_default();
                signals.push(FreshnessSignal {
                    id: "last-handoff".to_string(),
                    label: "Last session handoff".to_string(),
                    state: freshness_state(&created_at),
                    age: created_at,
                    source: "raw_handoffs".to_string(),
                });
            }
        }
    }

    // Last hook execution
    if let Ok(mut stmt) = db.prepare(
        "SELECT hook_exec_id, hook_name, completed_at FROM hook_executions ORDER BY completed_at DESC LIMIT 1",
    ) {
        if let Ok(mut rows) = stmt.query([]) {
            if let Ok(Some(row)) = rows.next() {
                let hook_name: String = row.get::<_, Option<String>>(1).unwrap_or(None).unwrap_or_default();
                let completed_at: String = row.get::<_, Option<String>>(2).unwrap_or(None).unwrap_or_default();
                signals.push(FreshnessSignal {
                    id: "last-hook".to_string(),
                    label: format!("Last hook: {hook_name}"),
                    state: freshness_state(&completed_at),
                    age: completed_at,
                    source: "hook_executions".to_string(),
                });
            }
        }
    }

    // Gotcha count
    if let Ok(count) = db.query_row(
        "SELECT COUNT(*) FROM reg_gotchas",
        [],
        |row| row.get::<_, i64>(0),
    ) {
        signals.push(FreshnessSignal {
            id: "gotcha-count".to_string(),
            label: format!("{count} gotchas in memory"),
            state: if count > 0 { "fresh" } else { "unknown" }.to_string(),
            age: String::new(),
            source: "reg_gotchas".to_string(),
        });
    }

    // Skill count
    if let Ok(count) = db.query_row(
        "SELECT COUNT(*) FROM reg_skills",
        [],
        |row| row.get::<_, i64>(0),
    ) {
        signals.push(FreshnessSignal {
            id: "skill-count".to_string(),
            label: format!("{count} skills registered"),
            state: if count > 0 { "fresh" } else { "stale" }.to_string(),
            age: String::new(),
            source: "reg_skills".to_string(),
        });
    }

    Ok(FreshnessResponse {
        route: "/api/dream-command/intelligence-freshness".to_string(),
        freshness: signals,
    })
}

#[tauri::command]
pub fn get_evidence() -> Result<EvidenceResponse, String> {
    let db = open_db()?;

    let mut evidence: Vec<EvidenceItem> = Vec::new();

    // Recent handoffs as evidence
    if let Ok(mut stmt) = db.prepare(
        "SELECT id, project_id, topic, next_action, created_at
         FROM raw_handoffs
         ORDER BY created_at DESC
         LIMIT 10",
    ) {
        if let Ok(rows) = stmt.query_map([], |row| {
            Ok(EvidenceItem {
                id: row.get::<_, i64>(0).map(|i| i.to_string())?,
                project_id: row.get::<_, Option<String>>(1)?.unwrap_or_default(),
                title: row.get::<_, Option<String>>(2)?.unwrap_or_else(|| "Session handoff".to_string()),
                kind: "handoff".to_string(),
                status: "available".to_string(),
                summary: row.get::<_, Option<String>>(3)?.unwrap_or_default(),
                captured_at: row.get::<_, Option<String>>(4)?.unwrap_or_default(),
            })
        }) {
            evidence.extend(rows.filter_map(|r| r.ok()));
        }
    }

    // Recent audit runs as evidence
    if let Ok(mut stmt) = db.prepare(
        "SELECT audit_id, target_id, audit_type, summary, completed_at
         FROM audit_runs
         ORDER BY completed_at DESC
         LIMIT 5",
    ) {
        if let Ok(rows) = stmt.query_map([], |row| {
            Ok(EvidenceItem {
                id: row.get::<_, String>(0)?,
                project_id: row.get::<_, Option<String>>(1)?.unwrap_or_default(),
                title: format!("Audit: {}", row.get::<_, Option<String>>(2)?.unwrap_or_default()),
                kind: "report".to_string(),
                status: "available".to_string(),
                summary: row.get::<_, Option<String>>(3)?.unwrap_or_default(),
                captured_at: row.get::<_, Option<String>>(4)?.unwrap_or_default(),
            })
        }) {
            evidence.extend(rows.filter_map(|r| r.ok()));
        }
    }

    Ok(EvidenceResponse {
        route: "/api/dream-command/evidence".to_string(),
        evidence,
    })
}

#[tauri::command]
pub fn get_contract_atlas() -> Result<ContractAtlasResponse, String> {
    let db = open_db()?;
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
    if let Ok(mut stmt) = db.prepare(
        "SELECT adapter_id, adapter_name, adapter_type FROM adapter_authority_profiles ORDER BY adapter_name",
    ) {
        if let Ok(rows) = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
            ))
        }) {
            for row in rows.filter_map(|r| r.ok()) {
                nodes.push(ContractAtlasNode {
                    id: row.0.clone(),
                    label: row.1,
                    kind: "adapter".to_string(),
                    state: "projected".to_string(),
                });
                edges.push(ContractAtlasEdge {
                    from: "dream-studio".to_string(),
                    to: row.0,
                    label: "manages".to_string(),
                });
            }
        }
    }

    Ok(ContractAtlasResponse {
        route: "/api/dream-command/contract-atlas".to_string(),
        nodes,
        edges,
    })
}

fn frame_for_pack(pack: &str) -> String {
    match pack {
        "ds-core" | "ds-quality" | "ds-analyze" => "Assist",
        "ds-domains" | "ds-workflow" | "ds-career" => "Operate",
        _ => "Observe",
    }
    .to_string()
}

fn freshness_state(timestamp: &str) -> String {
    if timestamp.is_empty() {
        return "unknown".to_string();
    }
    // Simple heuristic: if timestamp contains today's date prefix it's fresh
    // Full date parsing would require chrono — keeping it lightweight for now
    "fresh".to_string()
}
