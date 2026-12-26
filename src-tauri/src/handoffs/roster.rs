//! The agents as the hand-off tools see them (ADR 0022): the store of the app, read when a tool runs, so an agent made or moved
//! since the last call is the agent the next call finds.

use std::sync::{Arc, Mutex};

use super::tools::Roster;
use crate::agents::{Agent, AgentStore, NewAgent};

pub struct AgentRoster(pub Arc<Mutex<AgentStore>>);

impl AgentRoster {
    fn with<T>(&self, read: impl FnOnce(&AgentStore) -> T) -> T {
        read(&self.0.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

impl Roster for AgentRoster {
    fn get(&self, id: &str) -> Option<Agent> {
        self.with(|s| s.get(id).ok().flatten())
    }

    fn by_name(&self, project: &str, name: &str) -> Option<Agent> {
        self.with(|s| s.list(project).ok().and_then(|all| all.into_iter().find(|a| a.name == name)))
    }

    fn subordinates(&self, id: &str) -> Vec<Agent> {
        self.with(|s| {
            let Some(me) = s.get(id).ok().flatten() else { return Vec::new() };
            s.list(&me.project).unwrap_or_default().into_iter().filter(|a| a.orchestrator_id.as_deref() == Some(id)).collect()
        })
    }

    fn register(&self, caller: &Agent, name: &str, backend: &str, role: &str) -> Result<Agent, String> {
        let mut store = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let fresh = store.get(&caller.id).map_err(|e| e.to_string())?.ok_or_else(|| "you are not an agent of this project any more, so you cannot register one".to_string())?;
        if fresh.orchestrator_id.is_some() {
            return Err("only an agent that answers to nobody can register another agent".to_string());
        }
        let created = store
            .create(&NewAgent { project: fresh.project.clone(), name: name.to_string(), backend: backend.to_string(), model: None, role: role.to_string(), profile: Some("builder".to_string()) })
            .map_err(|e| e.to_string())?;
        match store.set_orchestrator(&created.id, Some(&fresh.id)) {
            Ok(agent) => Ok(agent),
            Err(error) => {
                let _ = store.remove(&created.id);
                Err(error.to_string())
            }
        }
    }
}
