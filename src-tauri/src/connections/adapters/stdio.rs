//! `mcp-stdio`: the server is a program the owner named, started by the gateway as a child process and spoken to over its
//! pipes. It is started on the first call and left running; a server nobody has called for [`Limits::idle`] is stopped
//! (ADR 0023 decision 9). Its environment is the safe few variables a program needs to run plus the secrets of the
//! connection: Dream Command's own environment is not passed on, so a credential the app holds for another purpose does not
//! reach a program the owner connected. One call at a time is made to a server.

use std::process::Stdio;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

use rmcp::transport::TokioChildProcess;
use rmcp::ServiceExt;
use serde_json::{Map, Value};

use super::{call_tool, list_tools, resolve_all, run, spawn, text_of, Adapter, AdapterError, Client, DreamClient, Limits, ToolOutput};
use crate::connections::{SecretPlace, SecretProvider, SecretValue, Tool};

/// The variables of this process a program needs in order to run at all.
const KEPT_ENVIRONMENT: &[&str] = &[
    "PATH", "PATHEXT", "SYSTEMROOT", "SYSTEMDRIVE", "WINDIR", "COMSPEC", "TEMP", "TMP", "TMPDIR", "HOME", "USERPROFILE", "APPDATA",
    "LOCALAPPDATA", "PROGRAMDATA", "PROGRAMFILES", "PROGRAMFILES(X86)", "PROGRAMW6432", "USER", "USERNAME", "LANG", "LC_ALL", "TERM",
];

struct Running {
    client: Client,
    /// What the server was started with: held for as long as it runs, and used to search what it says.
    secrets: Vec<SecretValue>,
    last_used: Instant,
    /// Which start this is, so a reaper of an earlier start does not stop a later one.
    start: u64,
}

pub struct StdioAdapter {
    command: String,
    arguments: Vec<String>,
    places: Vec<SecretPlace>,
    secrets: Arc<dyn SecretProvider>,
    limits: Limits,
    state: Arc<Mutex<(u64, Option<Running>)>>,
}

impl StdioAdapter {
    pub fn new(address: &[String], places: &[SecretPlace], secrets: Arc<dyn SecretProvider>, limits: Limits) -> Result<Self, AdapterError> {
        let (command, arguments) = address.split_first().ok_or_else(|| AdapterError::Refused("the connection has no command to start".to_string()))?;
        Ok(Self {
            command: command.clone(),
            arguments: arguments.to_vec(),
            places: places.to_vec(),
            secrets,
            limits,
            state: Arc::new(Mutex::new((0, None))),
        })
    }

    fn lock(&self) -> MutexGuard<'_, (u64, Option<Running>)> {
        self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Start the server if it is not running. A server that has closed on us is replaced, not asked again.
    async fn ensure(&self, state: &mut (u64, Option<Running>)) -> Result<(), AdapterError> {
        if state.1.as_ref().is_some_and(|r| !r.client.is_closed()) {
            return Ok(());
        }
        if let Some(old) = state.1.take() {
            shut(old).await;
        }
        let resolved = resolve_all(&self.secrets, &self.places)?;
        let mut command = tokio::process::Command::new(&self.command);
        command.args(&self.arguments).env_clear();
        for name in KEPT_ENVIRONMENT {
            if let Some(value) = std::env::var_os(name) {
                command.env(name, value);
            }
        }
        for (name, value) in &resolved {
            command.env(name, value.expose());
        }
        #[cfg(windows)]
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW: no console flashes up for a server
        let secrets: Vec<SecretValue> = resolved.into_iter().map(|(_, v)| v).collect();

        let (transport, _) = TokioChildProcess::builder(command)
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| AdapterError::Unavailable(format!("the server could not be started: {}", e.kind())))?;
        let started = tokio::time::timeout(self.limits.list, DreamClient.serve(transport)).await;
        let client = match started {
            Err(_) => return Err(AdapterError::Unavailable(format!("the server did not answer within {} seconds of starting", self.limits.list.as_secs()))),
            Ok(Err(e)) => return Err(AdapterError::Unavailable(text_of(format!("the server did not complete its start: {e}"), &secrets)?)),
            Ok(Ok(client)) => client,
        };
        state.0 += 1;
        let start = state.0;
        state.1 = Some(Running { client, secrets, last_used: Instant::now(), start });
        spawn(reap(self.state.clone(), self.limits.idle, start));
        Ok(())
    }

    /// Whatever happened, a server that did not answer is stopped, so the next call starts a clean one.
    async fn drop_on_trouble<T>(&self, state: &mut (u64, Option<Running>), result: &Result<T, AdapterError>) {
        if matches!(result, Err(AdapterError::Unavailable(_))) {
            if let Some(running) = state.1.take() {
                shut(running).await;
            }
        }
    }
}

async fn shut(running: Running) {
    let _ = tokio::time::timeout(std::time::Duration::from_secs(5), running.client.cancel()).await;
}

/// Stops the server of one start when it has had no call for `idle`.
async fn reap(state: Arc<Mutex<(u64, Option<Running>)>>, idle: std::time::Duration, start: u64) {
    let tick = (idle / 4).clamp(std::time::Duration::from_millis(20), std::time::Duration::from_secs(30));
    loop {
        tokio::time::sleep(tick).await;
        let stopping = {
            // A call in progress holds the lock: that server is in use, so it is looked at again next time.
            let Ok(mut guard) = state.try_lock() else { continue };
            match guard.1.as_ref() {
                Some(r) if r.start == start => {
                    if r.last_used.elapsed() >= idle {
                        guard.1.take()
                    } else {
                        None
                    }
                }
                _ => return,
            }
        };
        if let Some(running) = stopping {
            shut(running).await;
            return;
        }
    }
}

impl Adapter for StdioAdapter {
    fn list_tools(&self) -> Result<Vec<Tool>, AdapterError> {
        let mut state = self.lock();
        run(async {
            let result = match self.ensure(&mut state).await {
                Err(e) => Err(e),
                Ok(()) => {
                    let running = state.1.as_mut().expect("the server was just started");
                    let listed = list_tools(&running.client, self.limits.list, &running.secrets).await;
                    running.last_used = Instant::now();
                    listed
                }
            };
            self.drop_on_trouble(&mut state, &result).await;
            result
        })?
    }

    fn call(&self, tool: &str, arguments: Option<Map<String, Value>>) -> Result<ToolOutput, AdapterError> {
        let mut state = self.lock();
        run(async {
            let result = match self.ensure(&mut state).await {
                Err(e) => Err(e),
                Ok(()) => {
                    let running = state.1.as_mut().expect("the server was just started");
                    let called = call_tool(&running.client, tool, arguments, self.limits.call, &running.secrets).await;
                    running.last_used = Instant::now();
                    called
                }
            };
            self.drop_on_trouble(&mut state, &result).await;
            result
        })?
    }
}

impl Drop for StdioAdapter {
    fn drop(&mut self) {
        let running = self.state.lock().unwrap_or_else(|p| p.into_inner()).1.take();
        if let Some(running) = running {
            spawn(shut(running));
        }
    }
}
