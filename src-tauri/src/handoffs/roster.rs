//! The agents as the hand-off tools see them (ADR 0022): the store of the app, read when a tool runs, so an agent made or moved
//! since the last call is the agent the next call finds.

use std::sync::{Arc, Mutex};

use super::tools::Roster;
use crate::agents::{Agent, AgentStore};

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
}
