//! What a session that is an agent is given to reach the hand-off tools (ADR 0022): the MCP configuration the CLI is started
//! with, and a token of its own in its environment. The configuration names the token by its variable and never holds it.

use std::sync::Arc;

use super::mcp::SERVER_NAME;
use super::server::{Tokens, TOKEN_ENV};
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

pub struct HandoffAccess {
    url: String,
    tokens: Arc<Tokens>,
}

impl HandoffAccess {
    pub fn new(url: String, tokens: Arc<Tokens>) -> HandoffAccess {
        HandoffAccess { url, tokens }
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
        Some(ToolAccess { mcp_config: mcp_config(&self.url), env: vec![(TOKEN_ENV.to_string(), token)], release: Box::new(move || tokens.revoke_token(&mine)) })
    }
}
