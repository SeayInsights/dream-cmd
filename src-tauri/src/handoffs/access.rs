//! What a session that is an agent is given to reach the hand-off tools (ADR 0022): the MCP configuration the CLI is started
//! with, and a token of its own in its environment. The configuration names the token by its variable and never holds it.

use std::sync::Arc;

use super::mcp::SERVER_NAME;
use super::server::{Tokens, TOKEN_ENV};
use super::tools::ConnectionSlot;
use crate::supervisor::approval::ConnectionUse;
use crate::supervisor::backend::{StartSpec, ToolAccess, ToolAccessProvider};

/// The JSON for `--mcp-config`: one HTTP server, whose bearer token is the variable `TOKEN_ENV` the CLI fills in itself (seen to
/// work on Claude 2.1.331, ADR 0022).
pub fn mcp_config(url: &str) -> String {
    serde_json::json!({
        "mcpServers": {
            SERVER_NAME: {
                "type": "http",
                "url": url,
                "headers": {"Authorization": format!("Bearer ${{{TOKEN_ENV}}}")},
            }
        }
    })
    .to_string()
}

/// Which agent the owner has let use which connection, for the gate (ADR 0023 decision 11): the session names who is asking, the
/// tokens say which agent that session runs, and the connections hold the record. A session with no agent behind it, and
/// connections that are not attached, are errors, which the gate reads as "not yet".
pub struct AgentConnectionUse {
    tokens: Arc<Tokens>,
    connections: ConnectionSlot,
}

impl AgentConnectionUse {
    pub fn new(tokens: Arc<Tokens>, connections: ConnectionSlot) -> AgentConnectionUse {
        AgentConnectionUse { tokens, connections }
    }

    fn with_agent<T>(&self, session_id: &str, f: impl FnOnce(&dyn super::tools::ConnectionTools, &str) -> Result<T, String>) -> Result<T, String> {
        let agent = self.tokens.agent_for_session(session_id).ok_or_else(|| format!("session {session_id} is not running an agent"))?;
        let connections = self.connections.read().unwrap_or_else(|e| e.into_inner()).clone().ok_or_else(|| "the connections are not open".to_string())?;
        f(connections.as_ref(), &agent)
    }
}

impl ConnectionUse for AgentConnectionUse {
    fn approved(&self, session_id: &str, connection: &str) -> Result<bool, String> {
        self.with_agent(session_id, |c, agent| c.first_use_approved(agent, connection))
    }

    fn approve(&self, session_id: &str, connection: &str) -> Result<(), String> {
        self.with_agent(session_id, |c, agent| c.approve_first_use(agent, connection))
    }
}

pub struct HandoffAccess {
    url: String,
    tokens: Arc<Tokens>,
    /// The owner's connections, once they are attached to the server: where each agent's strict-mode switch is read.
    connections: Option<ConnectionSlot>,
}

impl HandoffAccess {
    pub fn new(url: String, tokens: Arc<Tokens>) -> HandoffAccess {
        HandoffAccess { url, tokens, connections: None }
    }

    /// The same, reading each agent's strict-mode switch from the connections in `slot` (nobody is strict while it is empty).
    pub fn with_connections(mut self, slot: ConnectionSlot) -> HandoffAccess {
        self.connections = Some(slot);
        self
    }
}

impl ToolAccessProvider for HandoffAccess {
    /// A token for this session's agent, or none for a session that is not one or when no token can be made (the session then
    /// starts without the tools, and the log says nothing of it: the tools are not offered, and an agent that calls them is told so by the CLI).
    fn access_for(&self, spec: &StartSpec) -> Option<ToolAccess> {
        let agent = spec.agent_id.as_deref()?;
        let token = match self.tokens.mint(&spec.session_id, agent) {
            Ok(t) => t,
            Err(why) => {
                log::error!("the hand-off tools are not offered to session {}: {why}", spec.session_id);
                return None;
            }
        };
        let (tokens, mine) = (self.tokens.clone(), token.clone());
        let strict = self.connections.as_ref().and_then(|slot| slot.read().unwrap_or_else(|e| e.into_inner()).clone()).is_some_and(|c| c.strict(agent));
        Some(ToolAccess { mcp_config: mcp_config(&self.url), env: vec![(TOKEN_ENV.to_string(), token)], release: Box::new(move || tokens.revoke_token(&mine)), strict_mcp: strict })
    }
}
