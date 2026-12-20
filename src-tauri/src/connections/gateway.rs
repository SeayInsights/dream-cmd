//! The owner's connections as the further tools of the hand-offs server (ADR 0023 decisions 3 and 6): what an agent is listed is
//! what the allowed-tools service offers it, under the name the agent calls it by, and a call goes through the service, which
//! reaches the connection only for a tool that is offered to that agent.

use serde_json::Value;

use super::service::{Connections, ConnectionsError};
use crate::handoffs::mcp::SERVER_NAME;
use crate::handoffs::tools::{ConnectionOutput, ConnectionTools, ListedTool};

/// The longest name of a tool as the model sees it, `mcp__<server>__<tool>`. The limit on a tool's name in the model's API is 64
/// characters of letters, digits, `_` and `-`, as reported in Claude Code's issues (a longer name is a 400 that breaks the session). Tried
/// on the installed CLI (2.1.331, `tests/gateway_real.rs`): names of 65 and 100 characters were listed, called and given to the gate whole,
/// with no error, and the CLI renamed a space to `_` itself. This is stricter than that CLI needs and is kept until the API's own limit is
/// checked: a tool over it is not offered, and the panel does not yet say why.
pub const MAX_MODEL_TOOL_NAME: usize = 64;

/// Whether the model can use a tool by this id once the CLI has put the server's prefix in front of it.
fn nameable(id: &str) -> bool {
    format!("mcp__{SERVER_NAME}__{id}").len() <= MAX_MODEL_TOOL_NAME && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn refused(text: String) -> ConnectionOutput {
    ConnectionOutput { content: vec![serde_json::json!({"type": "text", "text": text})], structured: None, is_error: true }
}

impl ConnectionTools for Connections {
    fn offered_to(&self, agent: &str) -> Vec<ListedTool> {
        match self.offered(agent) {
            Ok(tools) => tools
                .into_iter()
                .map(|o| ListedTool { name: format!("{}__{}", o.connection_name, o.tool.name), description: o.tool.description, schema: o.tool.input_schema })
                .filter(|t| nameable(&t.name))
                .collect(),
            Err(e) => {
                // an agent whose tools cannot be read has the hand-off tools and no others
                log::error!("the connection tools of agent {agent} are not offered: {e}");
                vec![]
            }
        }
    }

    fn strict(&self, agent: &str) -> bool {
        // a switch that cannot be read is read as on: an agent the owner meant to restrict is not started with the owner's other servers
        Connections::strict(self, agent).unwrap_or_else(|e| {
            log::error!("the strict-mode switch of agent {agent} could not be read, so it is treated as on: {e}");
            true
        })
    }

    fn first_use_approved(&self, agent: &str, connection: &str) -> Result<bool, String> {
        Connections::first_use_approved(self, agent, connection).map_err(|e| e.to_string())
    }

    fn approve_first_use(&self, agent: &str, connection: &str) -> Result<(), String> {
        Connections::approve_first_use(self, agent, connection).map_err(|e| e.to_string())
    }

    fn call_for(&self, agent: &str, name: &str, arguments: Value) -> Option<ConnectionOutput> {
        if !self.offered_to(agent).iter().any(|t| t.name == name) {
            return None;
        }
        let arguments = match arguments {
            Value::Null => None,
            Value::Object(map) => Some(map),
            _ => return Some(refused("the arguments of a tool are an object".to_string())),
        };
        match Connections::call(self, agent, name, arguments) {
            Ok(out) => Some(ConnectionOutput { content: out.content, structured: out.structured, is_error: out.is_error }),
            Err(ConnectionsError::NotOffered(_)) | Err(ConnectionsError::BadToolId(_)) => None,
            Err(e) => Some(refused(e.to_string())),
        }
    }
}
