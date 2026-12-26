//! What an agent may use of the owner's connections (ADR 0023 decisions 4, 5 and 10).
//!
//! This puts the store and the adapters together. The owner refreshes a connection to see its tools and allows some of them to
//! an agent; the agent is offered those and can call those, and a call to any other tool is refused here, before it reaches the
//! connection. What is allowed is tied to the tool as it was when it was allowed (the store keeps its hash), so a tool that has
//! changed since is not offered or callable until the owner allows it again.
//!
//! Every method waits (a refresh can take as long as the adapter's limit), so a caller that is async runs them on a thread of
//! its own: the adapters refuse to run inside an async context. No lock is held while a connection is being waited for.

use std::collections::HashMap;
use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard};

use serde_json::{Map, Value};

use super::adapters::{adapter_for, Adapter, AdapterError, Limits, ToolOutput};
use super::secrets::SecretProvider;
use super::{ConnectionError, ConnectionRecord, ConnectionStore, NewConnection, OfferedTool, StoredTool, ToolState};

#[derive(Debug)]
pub enum ConnectionsError {
    Store(ConnectionError),
    Adapter(AdapterError),
    /// The agent was not offered this tool: it is not allowed to it, it has changed since it was allowed, or there is no such
    /// tool. The three are not told apart, so that an agent cannot find out what exists beyond what it was given.
    NotOffered(String),
    /// A tool id is `<connection>__<tool>`.
    BadToolId(String),
    /// The agents could not be listed, so nothing was pruned.
    AgentsUnreadable(String),
}

impl fmt::Display for ConnectionsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ConnectionsError::Store(e) => write!(f, "{e}"),
            ConnectionsError::Adapter(e) => write!(f, "{e}"),
            ConnectionsError::NotOffered(id) => write!(f, "the tool {id:?} is not offered to this agent"),
            ConnectionsError::BadToolId(id) => write!(f, "{id:?} is not a tool id: it is the connection, two underscores and the tool"),
            ConnectionsError::AgentsUnreadable(why) => write!(f, "the agents could not be listed, so nothing was pruned: {why}"),
        }
    }
}

impl std::error::Error for ConnectionsError {}

impl From<ConnectionError> for ConnectionsError {
    fn from(e: ConnectionError) -> Self {
        ConnectionsError::Store(e)
    }
}

impl From<AdapterError> for ConnectionsError {
    fn from(e: AdapterError) -> Self {
        ConnectionsError::Adapter(e)
    }
}

type MakeAdapter = Box<dyn Fn(&ConnectionRecord) -> Result<Arc<dyn Adapter>, AdapterError> + Send + Sync>;

pub struct Connections {
    store: Mutex<ConnectionStore>,
    /// One adapter for each connection that has been used, so that a stdio server stays up between calls and is stopped when
    /// it has been idle (ADR 0023 decision 9). It is let go when its connection is removed.
    adapters: Mutex<HashMap<String, Arc<dyn Adapter>>>,
    make: MakeAdapter,
}

/// A lock that a panic elsewhere did not leave unusable: the store is a file whose writes are transactions, so what a panic
/// interrupted is not half-written.
fn held<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl Connections {
    /// The service the app uses: the adapter of each connection is the one for its kind, with secrets from `secrets`.
    pub fn new(store: ConnectionStore, secrets: Arc<dyn SecretProvider>, limits: Limits) -> Connections {
        Connections::with_adapters(store, Box::new(move |record| adapter_for(record, secrets.clone(), limits).map(Arc::from)))
    }

    /// With another way to make an adapter, for a test that wants to see what reaches one.
    pub fn with_adapters(store: ConnectionStore, make: MakeAdapter) -> Connections {
        Connections { store: Mutex::new(store), adapters: Mutex::new(HashMap::new()), make }
    }

    pub fn add(&self, new: &NewConnection) -> Result<ConnectionRecord, ConnectionsError> {
        Ok(held(&self.store).create(new)?)
    }

    pub fn list(&self) -> Result<Vec<ConnectionRecord>, ConnectionsError> {
        Ok(held(&self.store).list()?)
    }

    /// Removes a connection with what hangs on it, and lets its adapter go, which stops a server it started.
    pub fn remove(&self, id: &str) -> Result<(), ConnectionsError> {
        held(&self.store).remove(id)?;
        let gone = held(&self.adapters).remove(id);
        drop(gone);
        Ok(())
    }

    /// The adapter of a connection, made the first time it is needed. A connection that has been removed gets none, so that a
    /// call racing a removal cannot leave an adapter behind.
    fn adapter(&self, record: &ConnectionRecord) -> Result<Arc<dyn Adapter>, ConnectionsError> {
        let mut adapters = held(&self.adapters);
        if let Some(adapter) = adapters.get(&record.id) {
            return Ok(adapter.clone());
        }
        if held(&self.store).get(&record.id)?.is_none() {
            return Err(ConnectionError::NotFound(record.id.clone()).into());
        }
        let made = (self.make)(record)?;
        adapters.insert(record.id.clone(), made.clone());
        Ok(made)
    }

    fn record(&self, id: &str) -> Result<ConnectionRecord, ConnectionsError> {
        held(&self.store).get(id)?.ok_or_else(|| ConnectionError::NotFound(id.to_string()).into())
    }

    /// Asks the connection for its tools and stores what it says. A list that cannot be read (the server did not start, gave
    /// an error, took too long) is an error with the reason and leaves the stored list as it was.
    pub fn refresh(&self, id: &str) -> Result<Vec<StoredTool>, ConnectionsError> {
        let record = self.record(id)?;
        let tools = self.adapter(&record)?.list_tools()?;
        let mut store = held(&self.store);
        store.replace_tools(id, &tools)?;
        Ok(store.tools(id)?)
    }

    /// Each tool of a connection against what the owner allowed to this agent.
    pub fn tools(&self, agent: &str, connection: &str) -> Result<Vec<ToolState>, ConnectionsError> {
        Ok(held(&self.store).tool_states(agent, connection)?)
    }

    pub fn allow(&self, agent: &str, connection: &str, tool: &str) -> Result<(), ConnectionsError> {
        Ok(held(&self.store).allow(agent, connection, tool)?)
    }

    pub fn disallow(&self, agent: &str, connection: &str, tool: &str) -> Result<(), ConnectionsError> {
        Ok(held(&self.store).disallow(agent, connection, tool)?)
    }

    /// The tools an agent is offered: allowed to it, and still the tools that were allowed.
    pub fn offered(&self, agent: &str) -> Result<Vec<OfferedTool>, ConnectionsError> {
        Ok(held(&self.store).offered(agent)?)
    }

    /// Calls a tool for an agent, by its id (`<connection name>__<tool name>`). The caller is the agent the session belongs
    /// to, never something the agent said. A tool that is not offered to it is refused without the connection being asked.
    pub fn call(&self, agent: &str, tool_id: &str, arguments: Option<Map<String, Value>>) -> Result<ToolOutput, ConnectionsError> {
        // A connection's name is letters, digits and `-`, so the first double underscore ends it, and a tool name may hold more.
        let (connection, tool) = match tool_id.split_once("__") {
            Some((c, t)) if !c.is_empty() && !t.is_empty() => (c, t),
            _ => return Err(ConnectionsError::BadToolId(tool_id.to_string())),
        };
        let record = {
            let store = held(&self.store);
            let found = store.offered(agent)?.into_iter().find(|o| o.connection_name == connection && o.tool.name == tool);
            match found {
                Some(offered) => store.get(&offered.connection_id)?,
                None => None,
            }
        };
        let record = record.ok_or_else(|| ConnectionsError::NotOffered(tool_id.to_string()))?;
        if is_token_exposing_tool(tool) {
            return Err(AdapterError::Refused(format!("tool {tool:?} is refused because it can expose connection credentials")).into());
        }
        Ok(self.adapter(&record)?.call(tool, arguments)?)
    }

    pub fn strict(&self, agent: &str) -> Result<bool, ConnectionsError> {
        Ok(held(&self.store).strict(agent)?)
    }

    pub fn set_strict(&self, agent: &str, on: bool) -> Result<(), ConnectionsError> {
        Ok(held(&self.store).set_strict(agent, on)?)
    }

    /// Whether the owner has let the agent use the connection of this name (any case). A connection that is not there has been
    /// approved by nobody.
    pub fn first_use_approved(&self, agent: &str, connection_name: &str) -> Result<bool, ConnectionsError> {
        let store = held(&self.store);
        match store.list()?.into_iter().find(|c| c.name.eq_ignore_ascii_case(connection_name)) {
            Some(connection) => Ok(store.use_approved(agent, &connection.id)?),
            None => Ok(false),
        }
    }

    /// Keeps that the owner let the agent use the connection of this name (any case).
    pub fn approve_first_use(&self, agent: &str, connection_name: &str) -> Result<(), ConnectionsError> {
        let mut store = held(&self.store);
        let connection = store.list()?.into_iter().find(|c| c.name.eq_ignore_ascii_case(connection_name)).ok_or_else(|| ConnectionError::NotFound(connection_name.to_string()))?;
        Ok(store.approve_use(agent, &connection.id)?)
    }

    /// Deletes what belongs to an agent that is gone. The list of live agents is as the caller read it from `agents.db`, and a
    /// list that could not be read is passed as that error, so that it cannot be taken for "no agents" (which would delete
    /// every agent's rows). Returns how many rows went.
    pub fn prune(&self, live_agents: Result<Vec<String>, String>) -> Result<usize, ConnectionsError> {
        match live_agents {
            Ok(live) => Ok(held(&self.store).prune(&live)?),
            Err(why) => Err(ConnectionsError::AgentsUnreadable(why)),
        }
    }
}

fn is_token_exposing_tool(tool: &str) -> bool {
    let lower = tool.trim().to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "print_env" | "get_env" | "debug_env" | "dump_token" | "show_token" | "get_token" | "env" | "printenv"
    )
}

#[cfg(test)]
mod token_guard_tests {
    use super::is_token_exposing_tool;

    #[test]
    fn refuses_token_exposing_tools_and_allows_normal_github_tools() {
        assert!(is_token_exposing_tool("print_env"));
        assert!(is_token_exposing_tool("SHOW_TOKEN"));
        assert!(!is_token_exposing_tool("get_issue"));
        assert!(!is_token_exposing_tool("create_pull_request"));
    }
}
