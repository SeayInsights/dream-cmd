// Skills of a project live in agents.db beside the agents (layout 3): imported text, and which agent each is equipped on.

mod support;

use dream_command_lib::agents::{APPLICATION_ID, AgentError, AgentStore, NewAgent, SkillDraft, SkillLink};
use rusqlite::Connection;
use support::Dir;

const PROJECT: &str = "C:/work/app";

fn made(store: &mut AgentStore, project: &str, name: &str) -> dream_command_lib::agents::Agent {
    store
        .create(&NewAgent { project: project.to_string(), name: name.to_string(), backend: "claude".into(), model: None, role: String::new(), profile: None })
        .unwrap()
}

#[test]
fn a_layout_2_file_gains_skill_tables_and_keeps_its_agent() {
    let dir = Dir::new();
    let path = dir.path().join("agents.db");
    {
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch(&format!(
            "CREATE TABLE agents (
                 id TEXT PRIMARY KEY, project TEXT NOT NULL, name TEXT NOT NULL, backend TEXT NOT NULL,
                 model TEXT, role TEXT NOT NULL, orchestrator_id TEXT, profile TEXT, UNIQUE (project, name)
             );
             INSERT INTO agents (id, project, name, backend, model, role, orchestrator_id, profile)
             VALUES ('a1', 'C:/work', 'writer', 'claude', NULL, 'drafts', NULL, 'builder');
             PRAGMA application_id = {APPLICATION_ID};
             PRAGMA user_version = 2;"
        ))
        .unwrap();
    }
    let store = AgentStore::open(&path).unwrap();
    let agent = store.get("a1").unwrap().unwrap();
    assert_eq!(agent.profile.as_deref(), Some("builder"));
    assert_eq!(agent.role, "drafts");
    assert!(store.list_skills("C:/work").unwrap().skills.is_empty());
    let version: i64 = Connection::open(&path).unwrap().query_row("PRAGMA user_version", [], |r| r.get(0)).unwrap();
    assert_eq!(version, 3);
}

#[test]
fn a_skill_is_stored_equipped_and_kept_when_its_agent_is_removed() {
    let dir = Dir::new();
    let mut store = AgentStore::open(&dir.path().join("agents.db")).unwrap();
    let writer = made(&mut store, PROJECT, "writer");
    let other = made(&mut store, "C:/work/other", "writer");
    let saved = store
        .save_skills(
            PROJECT,
            &[SkillDraft { id: "review-1".into(), name: " Review ".into(), description: "Looks.".into(), body: "Name the risk.\nThen stop.".into() }],
            &[SkillLink { agent_id: writer.id.clone(), skill_id: "review-1".into() }],
        )
        .unwrap();
    assert_eq!(saved.skills[0].name, "Review");
    assert_eq!(saved.skills[0].body, "Name the risk.\nThen stop.");
    assert_eq!(saved.equipped, vec![SkillLink { agent_id: writer.id.clone(), skill_id: "review-1".into() }]);

    assert!(matches!(
        store.save_skills(
            PROJECT,
            &[SkillDraft { id: "review-1".into(), name: "Review".into(), description: String::new(), body: "x".into() }],
            &[SkillLink { agent_id: other.id, skill_id: "review-1".into() }]
        ),
        Err(AgentError::Invalid(_))
    ));
    assert_eq!(store.list_skills(PROJECT).unwrap().equipped.len(), 1, "a refused save leaves the equipment");

    store.remove(&writer.id).unwrap();
    let left = store.list_skills(PROJECT).unwrap();
    assert_eq!(left.skills.len(), 1, "the skill stays in the project");
    assert!(left.equipped.is_empty(), "equipment leaves with the agent");

    store.save_skills(PROJECT, &[], &[]).unwrap();
    assert!(store.list_skills(PROJECT).unwrap().skills.is_empty());
}
