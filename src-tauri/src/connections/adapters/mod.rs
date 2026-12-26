//! The adapters of ADR 0023 (decisions 2, 5, 8 and 9): one for each kind of connection, with two jobs, list the tools and
//! call one. `mcp-stdio` starts the server as a child process and `mcp-http` speaks MCP's streamable HTTP transport; both
//! use the official Rust SDK (`rmcp`) for the wire, so a change in the protocol is a change of that dependency and of
//! nothing outside this folder: no `rmcp` type crosses this module's edge, only [`Tool`] and plain JSON.
//!
//! The secrets of a connection are resolved here, for the adapter that needs them, and nowhere else. They go into the
//! environment of a spawned server or into the headers of one HTTP session, never onto a command line. What comes back,
//! a result or an error, is searched for them before it leaves, and one that holds a credential is replaced by a fixed
//! sentence.
//!
//! The adapters are synchronous on the outside, as the gateway is: each call runs on a runtime of its own, so it must not
//! be made from a thread that is running async code (a Tauri command should use `spawn_blocking`). It says so and does
//! not panic if it is.

pub(crate) mod http;
pub(crate) mod http_api;
mod stdio;

use std::future::Future;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use rmcp::model::{ClientCapabilities, ClientConfig, Implementation};
use rmcp::service::{RoleClient, RunningService, ServiceError};
use rmcp::ClientHandler;
use serde_json::{Map, Value};

use super::{ConnectionKind, ConnectionRecord, SecretError, SecretPlace, SecretProvider, SecretValue, Tool};

pub use http::HttpAdapter;
pub use http_api::HttpApiAdapter;
pub use stdio::StdioAdapter;

/// How long each thing may take. The first two are the ADR's and the owner's; the last is how long a server that nobody
/// has called is left running.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// To start a server or open a session, and to list its tools (ADR 0023 decision 5).
    pub list: Duration,
    /// For one tool call.
    pub call: Duration,
    /// A stdio server with no call for this long is stopped (decision 9).
    pub idle: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self { list: Duration::from_secs(30), call: Duration::from_secs(60), idle: Duration::from_secs(600) }
    }
}

/// What a tool call gave back, as the server wrote it: MCP content blocks as JSON, and the structured result if there was one.
#[derive(Clone, Debug, PartialEq)]
pub struct ToolOutput {
    pub content: Vec<Value>,
    pub structured: Option<Value>,
    pub is_error: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AdapterError {
    /// The server could not be started or reached, closed on us, or did not answer in time.
    Unavailable(String),
    /// The server answered with an error of its own.
    Server(String),
    /// Nothing was sent: the call was refused here, and the text says why.
    Refused(String),
    /// A credential of the connection could not be had, so the call failed (ADR 0023 decision 8).
    Secret(SecretError),
    /// The text of an error or a result held a credential of the connection.
    Withheld,
}

impl std::fmt::Display for AdapterError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AdapterError::Unavailable(why) => write!(f, "the connection is unavailable: {why}"),
            AdapterError::Server(why) => write!(f, "the server answered with an error: {why}"),
            AdapterError::Refused(why) => write!(f, "refused: {why}"),
            AdapterError::Secret(e) => write!(f, "{e}"),
            AdapterError::Withheld => f.write_str("the result held a credential and was withheld"),
        }
    }
}

impl std::error::Error for AdapterError {}

pub trait Adapter: Send + Sync {
    /// The tools of the connection, as it gives them.
    fn list_tools(&self) -> Result<Vec<Tool>, AdapterError>;
    /// One tool, with the arguments the agent gave it.
    fn call(&self, tool: &str, arguments: Option<Map<String, Value>>) -> Result<ToolOutput, AdapterError>;
}

/// The adapter for a connection. It checks the record's address and starts nothing.
pub fn adapter_for(record: &ConnectionRecord, secrets: Arc<dyn SecretProvider>, limits: Limits) -> Result<Box<dyn Adapter>, AdapterError> {
    match record.kind {
        ConnectionKind::McpStdio => Ok(Box::new(StdioAdapter::new(&record.address, &record.secrets, secrets, limits)?)),
        ConnectionKind::McpHttp => Ok(Box::new(HttpAdapter::new(&record.address, &record.secrets, secrets, limits)?)),
        ConnectionKind::HttpApi => Ok(Box::new(HttpApiAdapter::new(&record.address, &record.secrets, secrets, limits)?)),
    }
}

// ---- shared by both adapters ----

const MAX_TEXT: usize = 500;

/// What the server answered, as the owner may read it: a credential makes it a fixed sentence, and a long one is cut.
pub(crate) fn text_of(text: String, secrets: &[SecretValue]) -> Result<String, AdapterError> {
    if secrets.iter().any(|s| text.contains(s.expose())) {
        return Err(AdapterError::Withheld);
    }
    Ok(match text.char_indices().nth(MAX_TEXT) {
        Some((at, _)) => format!("{}...", &text[..at]),
        None => text,
    })
}

fn value_holds(value: &Value, secrets: &[SecretValue]) -> bool {
    match value {
        Value::String(s) => secrets.iter().any(|x| s.contains(x.expose())),
        Value::Number(n) => {
            let shown = n.to_string();
            secrets.iter().any(|x| shown.contains(x.expose()))
        }
        Value::Array(items) => items.iter().any(|v| value_holds(v, secrets)),
        Value::Object(map) => map.iter().any(|(k, v)| secrets.iter().any(|x| k.contains(x.expose())) || value_holds(v, secrets)),
        _ => false,
    }
}

/// Resolve every secret place of a connection, for one start or one session. The first that fails fails the whole call.
pub(crate) fn resolve_all(provider: &Arc<dyn SecretProvider>, places: &[SecretPlace]) -> Result<Vec<(String, SecretValue)>, AdapterError> {
    places.iter().map(|p| provider.resolve(&p.reference).map(|v| (p.name.clone(), v)).map_err(AdapterError::Secret)).collect()
}

fn runtime() -> &'static tokio::runtime::Runtime {
    static RUNTIME: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("dream-command-connections")
            .enable_all()
            .build()
            .expect("the runtime of the connection adapters")
    })
}

/// Run async work from the synchronous side. A `spawn_blocking` thread may do it (the shipped app does); a thread that is polling an
/// async task may not, and tokio panics there, so that panic is caught and refused. (A guard that refused every thread with a runtime
/// handle refused the blocking thread too, and "Read tools" never worked in the app: found 2026-12-20.) Any other panic is the
/// adapter's own, and is said so: it is not a thread problem.
pub(crate) fn run<F: Future>(work: F) -> Result<F::Output, AdapterError> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| runtime().block_on(work))).map_err(|payload| {
        let said = payload.downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| payload.downcast_ref::<String>().cloned()).unwrap_or_default();
        if said.contains("Cannot start a runtime from within a runtime") {
            AdapterError::Refused("an adapter could not run on this thread: call it from a thread that is not running async code (use spawn_blocking)".to_string())
        } else {
            AdapterError::Server("the adapter stopped unexpectedly".to_string())
        }
    })
}

pub(crate) fn spawn<F: Future<Output = ()> + Send + 'static>(work: F) {
    runtime().spawn(work);
}

/// What identifies Dream Command to a server.
pub(crate) struct DreamClient;

impl ClientHandler for DreamClient {
    fn get_info(&self) -> ClientConfig {
        ClientConfig::new(ClientCapabilities::default(), Implementation::new("dream-command", env!("CARGO_PKG_VERSION")))
    }
}

pub(crate) type Client = RunningService<RoleClient, DreamClient>;

fn failed(e: ServiceError, secrets: &[SecretValue]) -> AdapterError {
    let server_said = matches!(e, ServiceError::McpError(_));
    match text_of(e.to_string(), secrets) {
        Err(withheld) => withheld,
        Ok(text) if server_said => AdapterError::Server(text),
        Ok(text) => AdapterError::Unavailable(text),
    }
}

fn timed_out(what: &str, after: Duration) -> AdapterError {
    AdapterError::Unavailable(format!("{what} took longer than {} seconds", after.as_secs()))
}

pub(crate) async fn list_tools(client: &Client, within: Duration, secrets: &[SecretValue]) -> Result<Vec<Tool>, AdapterError> {
    let listed = tokio::time::timeout(within, client.peer().list_all_tools()).await.map_err(|_| timed_out("listing the tools", within))?;
    let tools = listed.map_err(|e| failed(e, secrets))?;
    tools
        .iter()
        .map(|t| {
            let json = serde_json::to_value(t).map_err(|_| AdapterError::Server("a tool of the list could not be read".to_string()))?;
            let name = json.get("name").and_then(Value::as_str).unwrap_or_default().to_string();
            let description = json.get("description").and_then(Value::as_str).unwrap_or_default().to_string();
            let input_schema = json.get("inputSchema").cloned().unwrap_or(Value::Null);
            Ok(Tool { name, description, input_schema })
        })
        .collect()
}

pub(crate) async fn call_tool(client: &Client, tool: &str, arguments: Option<Map<String, Value>>, within: Duration, secrets: &[SecretValue]) -> Result<ToolOutput, AdapterError> {
    let mut params = rmcp::model::CallToolRequestParams::new(tool.to_string());
    params.arguments = arguments;
    let done = tokio::time::timeout(within, client.peer().call_tool(params)).await.map_err(|_| timed_out("the call", within))?;
    let result = done.map_err(|e| failed(e, secrets))?;
    let json = serde_json::to_value(&result).map_err(|_| AdapterError::Server("the result could not be read".to_string()))?;
    let content = json.get("content").and_then(Value::as_array).cloned().unwrap_or_default();
    let structured = json.get("structuredContent").cloned();
    let is_error = json.get("isError").and_then(Value::as_bool).unwrap_or(false);
    if content.iter().any(|c| value_holds(c, secrets)) || structured.as_ref().is_some_and(|s| value_holds(s, secrets)) {
        return Err(AdapterError::Withheld);
    }
    Ok(ToolOutput { content, structured, is_error })
}

#[cfg(test)]
mod tests {
    use super::*;

    // The shipped app calls an adapter from a `spawn_blocking` thread (commands/connections.rs `run`). Found 2026-12-20 in the real app:
    // the old guard refused that thread because a blocking thread still has a runtime handle, so "Read tools" never worked.
    #[test]
    fn an_adapter_runs_from_a_blocking_thread_and_is_refused_on_an_async_one() {
        let host = tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap();
        host.block_on(async {
            assert_eq!(tokio::task::spawn_blocking(|| run(async { 7 })).await.unwrap().unwrap(), 7);
            assert!(matches!(tokio::spawn(async { run(async { 7 }) }).await.unwrap(), Err(AdapterError::Refused(_))));
        });
    }

    // review of PR 55: a panic inside the adapter's own future is not a thread problem and must not send the owner to "use spawn_blocking".
    #[test]
    fn a_panic_inside_the_adapters_own_work_is_not_reported_as_a_thread_problem() {
        let outcome = std::thread::spawn(|| run(async { panic!("the adapter broke") })).join().unwrap();
        let said = outcome.map(|_: ()| ()).unwrap_err().to_string();
        assert!(!said.contains("spawn_blocking"), "{said}");
    }
}
