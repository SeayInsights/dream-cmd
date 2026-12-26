//! The webview's commands for the owner's connections (work order 9b95afbf, ADR 0023). The work is `ConnectionsApi`, which a test
//! runs without a window; each Tauri command hands what it was given to it on a thread of its own (a refresh waits for a server,
//! and the adapters refuse to run inside an async context), and nothing more.
//!
//! Allowing a tool to an agent and turning an agent's strict mode on are refused for an agent that is not there, and when the agents
//! file cannot be read (nobody can then say whether the agent is there), and each such write prunes what belongs to agents that
//! are gone, so that `connections.db` cannot keep a deleted agent's tools. A secret's value passes through `secret_set` once, into
//! the operating system's store, and is in nothing the window is told: not an answer, not an error, not the log.

use std::path::Path;
use std::sync::{Arc, OnceLock};

use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use crate::commands::sessions::SessionsState;
use crate::connections::{
    ConnectionError, ConnectionKind, ConnectionRecord, ConnectionStore, Connections, ConnectionsError, EnvProvider, KeychainProvider, Limits, NewConnection, SecretError, SecretPlace,
    Secrets, StoredTool, ToolState, AdapterError,
};

/// Why a call did not do what was asked, as the webview reads it: a `code` to act on and a `message` to show.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct CommandError {
    pub code: String,
    pub message: String,
}

impl CommandError {
    pub fn new(code: &str, message: impl Into<String>) -> CommandError {
        CommandError { code: code.to_string(), message: message.into() }
    }
}

impl std::fmt::Display for CommandError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

fn from_connections(e: ConnectionsError) -> CommandError {
    let code = match &e {
        ConnectionsError::Store(ConnectionError::Invalid(_)) | ConnectionsError::Adapter(AdapterError::Refused(_)) | ConnectionsError::BadToolId(_) => "invalid",
        ConnectionsError::Store(ConnectionError::NotFound(_)) => "not_found",
        ConnectionsError::Store(ConnectionError::NameTaken(_)) => "name_taken",
        ConnectionsError::Store(_) => "connections_unavailable",
        ConnectionsError::Adapter(AdapterError::Secret(_)) => "credential_unavailable",
        ConnectionsError::Adapter(AdapterError::Withheld) => "withheld",
        ConnectionsError::Adapter(_) => "connection_unavailable",
        ConnectionsError::NotOffered(_) => "not_offered",
        ConnectionsError::AgentsUnreadable(_) => "agents_unavailable",
    };
    CommandError::new(code, e.to_string())
}

fn from_secret(e: SecretError) -> CommandError {
    CommandError::new(if matches!(e, SecretError::BadReference(_)) { "invalid" } else { "credential_unavailable" }, e.to_string())
}

/// The ids of every agent, as `agents.db` gives them, or why they could not be read.
pub type AgentIds = Arc<dyn Fn() -> Result<Vec<String>, String> + Send + Sync>;

pub struct ConnectionsApi {
    service: Arc<Connections>,
    secrets: Arc<Secrets>,
    keychain: Arc<KeychainProvider>,
    agents: AgentIds,
}

impl ConnectionsApi {
    /// Opens (or makes) `connections/connections.db` under the app's data directory. The environment and `keychain` are the two
    /// places a secret can be named; the same keychain is where `secret_set` puts one, so a reference to it finds it.
    pub fn open(app_data_dir: &Path, keychain: Arc<KeychainProvider>, agents: AgentIds) -> Result<ConnectionsApi, CommandError> {
        let folder = app_data_dir.join("connections");
        std::fs::create_dir_all(&folder).map_err(|e| CommandError::new("connections_unavailable", format!("the connections folder {} could not be made: {e}", folder.display())))?;
        let store = ConnectionStore::open(&folder.join("connections.db")).map_err(|e| from_connections(e.into()))?;
        let secrets = Arc::new(
            Secrets::empty()
                .with("env", Box::new(EnvProvider))
                .with("keychain", Box::new(keychain.clone()))
                .with("bitwarden", Box::new(crate::profiles::BitwardenProvider::native(keychain.clone())))
                .with("op", Box::new(crate::profiles::OnePasswordProvider::native(keychain.clone()))),
        );
        let service = Arc::new(Connections::new(store, secrets.clone(), Limits::default()));
        let api = ConnectionsApi { service, secrets, keychain, agents };
        api.sync_env_secrets();
        Ok(api)
    }

    fn sync_env_secrets(&self) {
        if let Ok(list) = self.service.list() {
            let refs = list.into_iter().flat_map(|c| c.secrets.into_iter().map(|s| s.reference));
            crate::connections::secrets::set_connection_env_secrets(refs);
        }
    }

    pub fn list(&self) -> Result<Vec<ConnectionRecord>, CommandError> {
        self.service.list().map_err(from_connections)
    }

    pub fn add(&self, name: &str, kind: &str, address: Vec<String>, secrets: Vec<SecretPlace>) -> Result<ConnectionRecord, CommandError> {
        let kind = ConnectionKind::parse(kind).ok_or_else(|| CommandError::new("invalid", format!("{kind:?} is not a kind of connection: it is mcp-stdio, mcp-http, or http-api")))?;
        let record = self.service.add(&NewConnection { name: name.to_string(), kind, address, secrets }).map_err(from_connections)?;
        self.sync_env_secrets();
        Ok(record)
    }

    pub fn remove(&self, id: &str) -> Result<(), CommandError> {
        self.service.remove(id).map_err(from_connections)?;
        self.sync_env_secrets();
        Ok(())
    }

    /// Asks the connection for its tools (it may take as long as the adapter's limit) and keeps what it says.
    pub fn refresh(&self, id: &str) -> Result<Vec<StoredTool>, CommandError> {
        self.service.refresh(id).map_err(from_connections)
    }

    /// Each tool of a connection against what the owner allowed to this agent.
    pub fn tools(&self, agent: &str, connection: &str) -> Result<Vec<ToolState>, CommandError> {
        self.service.tools(agent, connection).map_err(from_connections)
    }

    pub fn allow(&self, agent: &str, connection: &str, tool: &str) -> Result<(), CommandError> {
        let live = self.live_agent(agent)?;
        self.service.allow(agent, connection, tool).map_err(from_connections)?;
        self.prune(live);
        Ok(())
    }

    pub fn disallow(&self, agent: &str, connection: &str, tool: &str) -> Result<(), CommandError> {
        self.service.disallow(agent, connection, tool).map_err(from_connections)
    }

    pub fn strict(&self, agent: &str) -> Result<bool, CommandError> {
        self.service.strict(agent).map_err(from_connections)
    }

    pub fn set_strict(&self, agent: &str, on: bool) -> Result<(), CommandError> {
        let live = self.live_agent(agent)?;
        self.service.set_strict(agent, on).map_err(from_connections)?;
        self.prune(live);
        Ok(())
    }

    /// Puts a secret under `entry`. A connection secret goes to the operating system's store. A Bitwarden or 1Password
    /// token is held for this process and removed from that store. The value is not returned.
    pub fn secret_set(&self, entry: &str, value: &str) -> Result<(), CommandError> {
        self.keychain.store(entry, value).map_err(from_secret)
    }

    pub fn secret_remove(&self, entry: &str) -> Result<(), CommandError> {
        self.keychain.remove(entry).map_err(from_secret)
    }

    /// Whether the reference (`keychain:notion`, `bitwarden:SECRET_ID`) names something that is there, without handing it on.
    pub fn secret_exists(&self, reference: &str) -> Result<bool, CommandError> {
        use crate::connections::SecretProvider;
        self.secrets.exists(reference).map_err(from_secret)
    }

    /// Opens keychain reads for this process. The operating system does not ask again on each read.
    pub fn secret_unlock(&self) -> Result<(), CommandError> {
        self.keychain.unlock();
        Ok(())
    }

    /// The agents as they are now, when `agent` is one of them.
    fn live_agent(&self, agent: &str) -> Result<Vec<String>, CommandError> {
        let live = (self.agents)().map_err(|why| CommandError::new("agents_unavailable", format!("the agents could not be listed, so nothing was changed: {why}")))?;
        if live.iter().any(|id| id == agent) {
            Ok(live)
        } else {
            Err(CommandError::new("unknown_agent", format!("there is no agent {agent:?}")))
        }
    }

    /// What belongs to an agent that is gone is deleted when something is written. A failure here is not the owner's to act on.
    fn prune(&self, live: Vec<String>) {
        if let Err(why) = self.service.prune(Ok(live)) {
            log::warn!("connections.db could not be pruned: {why}");
        }
    }
}

/// Holds the api, or the reason there is none: the app still opens when the connections file cannot, and every command then says why.
pub struct ConnectionsState {
    api: OnceLock<Result<Arc<ConnectionsApi>, CommandError>>,
    keychain: OnceLock<Arc<KeychainProvider>>,
}

impl ConnectionsState {
    pub fn new() -> ConnectionsState {
        ConnectionsState { api: OnceLock::new(), keychain: OnceLock::new() }
    }

    /// The store account profiles scope. The same value `start_in` gave the connections.
    pub fn keychain(&self) -> Option<Arc<KeychainProvider>> {
        self.keychain.get().cloned()
    }

    /// Opens the connections from the app's data directory. Called once, at start, after the sessions: the agents are read
    /// from their supervisor.
    pub fn start(&self, app: &AppHandle, sessions: &SessionsState) {
        match app.path().app_data_dir() {
            Ok(dir) => {
                let keychain = Arc::new(KeychainProvider::native().unwrap_or_else(|_| KeychainProvider::without_store()));
                self.start_in(&dir, keychain, sessions);
            }
            Err(e) => {
                let why = CommandError::new("connections_unavailable", format!("the app's data directory is not known: {e}"));
                log::error!("connections are unavailable: {why}");
                let _ = self.api.set(Err(why));
            }
        }
    }

    /// `start`, with the folder and the keychain given (a test gives its own). The connections' tools are attached to the
    /// supervisor's hand-offs server, so that an agent's session is offered those allowed to it (ADR 0023 decision 6).
    pub fn start_in(&self, dir: &Path, keychain: Arc<KeychainProvider>, sessions: &SessionsState) {
        let _ = self.keychain.set(keychain.clone());
        let supervisor = sessions.get();
        let agents: AgentIds = {
            let supervisor = supervisor.clone();
            Arc::new(move || match &supervisor {
                Ok(supervisor) => supervisor.agent_ids().map_err(|e| e.to_string()),
                Err(why) => Err(why.to_string()),
            })
        };
        let opened = ConnectionsApi::open(dir, keychain, agents).map(Arc::new);
        match (&opened, &supervisor) {
            (Ok(api), Ok(supervisor)) => supervisor.attach_connections(api.service.clone()),
            (Err(why), _) => log::error!("connections are unavailable: {why}"),
            (Ok(_), Err(why)) => log::error!("the connection tools are not served to agents: {why}"),
        }
        let _ = self.api.set(opened);
    }

    pub fn get(&self) -> Result<Arc<ConnectionsApi>, CommandError> {
        match self.api.get() {
            Some(Ok(api)) => Ok(api.clone()),
            Some(Err(why)) => Err(why.clone()),
            None => Err(CommandError::new("connections_unavailable", "the connections have not started yet")),
        }
    }
}

async fn run<T: Send + 'static>(state: &ConnectionsState, work: impl FnOnce(&ConnectionsApi) -> Result<T, CommandError> + Send + 'static) -> Result<T, CommandError> {
    let api = state.get()?;
    tauri::async_runtime::spawn_blocking(move || work(&api)).await.map_err(|e| CommandError::new("connections_unavailable", format!("the work did not finish: {e}")))?
}

#[tauri::command]
pub async fn connection_list(state: State<'_, ConnectionsState>) -> Result<Vec<ConnectionRecord>, CommandError> {
    run(&state, |api| api.list()).await
}

#[tauri::command]
pub async fn connection_add(state: State<'_, ConnectionsState>, name: String, kind: String, address: Vec<String>, secrets: Vec<SecretPlace>) -> Result<ConnectionRecord, CommandError> {
    run(&state, move |api| api.add(&name, &kind, address, secrets)).await
}

#[tauri::command]
pub async fn connection_remove(state: State<'_, ConnectionsState>, id: String) -> Result<(), CommandError> {
    run(&state, move |api| api.remove(&id)).await
}

#[tauri::command]
pub async fn connection_refresh(state: State<'_, ConnectionsState>, id: String) -> Result<Vec<StoredTool>, CommandError> {
    run(&state, move |api| api.refresh(&id)).await
}

#[tauri::command]
pub async fn connection_tools(state: State<'_, ConnectionsState>, agent: String, connection: String) -> Result<Vec<ToolState>, CommandError> {
    run(&state, move |api| api.tools(&agent, &connection)).await
}

#[tauri::command]
pub async fn connection_allow(state: State<'_, ConnectionsState>, agent: String, connection: String, tool: String) -> Result<(), CommandError> {
    run(&state, move |api| api.allow(&agent, &connection, &tool)).await
}

#[tauri::command]
pub async fn connection_disallow(state: State<'_, ConnectionsState>, agent: String, connection: String, tool: String) -> Result<(), CommandError> {
    run(&state, move |api| api.disallow(&agent, &connection, &tool)).await
}

#[tauri::command]
pub async fn connection_strict(state: State<'_, ConnectionsState>, agent: String) -> Result<bool, CommandError> {
    run(&state, move |api| api.strict(&agent)).await
}

#[tauri::command]
pub async fn connection_set_strict(state: State<'_, ConnectionsState>, agent: String, on: bool) -> Result<(), CommandError> {
    run(&state, move |api| api.set_strict(&agent, on)).await
}

#[tauri::command]
pub async fn connection_secret_set(state: State<'_, ConnectionsState>, entry: String, value: String) -> Result<(), CommandError> {
    run(&state, move |api| api.secret_set(&entry, &value)).await
}

#[tauri::command]
pub async fn connection_secret_remove(state: State<'_, ConnectionsState>, entry: String) -> Result<(), CommandError> {
    run(&state, move |api| api.secret_remove(&entry)).await
}

#[tauri::command]
pub async fn connection_secret_exists(state: State<'_, ConnectionsState>, reference: String) -> Result<bool, CommandError> {
    run(&state, move |api| api.secret_exists(&reference)).await
}

#[tauri::command]
pub async fn connection_secret_unlock(state: State<'_, ConnectionsState>) -> Result<(), CommandError> {
    run(&state, |api| api.secret_unlock()).await
}
