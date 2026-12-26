//! What an Antigravity (`agy acp`) start is made of: the program, its arguments, the environment allow-list, the sandbox
//! choice, and the record mapping Dream Command session ids to Antigravity ACP session ids (ADR 0009, ADR 0028).

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// How tool approvals reach the owner (the same two words Claude and Codex use).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Approvals {
    /// Nothing is put to the owner: every `session/request_permission` the ACP server sends is immediately answered with
    /// its `reject_once` option.
    Refuse,
    /// Every `session/request_permission` the ACP server sends is put to this host's approval gate and owner.
    #[default]
    AskHost,
}

/// Whether `agy acp` runs with `--sandbox` enabled.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Sandbox {
    /// `--sandbox`: Antigravity's terminal sandbox is enabled. Verified working on Windows 11 with `agy` 1.6.2 (ADR 0028).
    #[default]
    Enabled,
    /// No `--sandbox` flag: allowed commands run with the owner's own rights and only the gate's answer stands in front of
    /// them. Refused together with `Approvals::Refuse`.
    Disabled,
}

#[derive(Debug, Clone)]
pub struct AntigravityOptions {
    pub program: PathBuf,
    /// The default model for sessions when the agent or caller names none. `None`: keep the server's default model.
    pub model: Option<String>,
    pub approvals: Approvals,
    pub sandbox: Sandbox,
    /// Where `acp-sessions.json` is kept. `None`: sessions cannot be resumed across process restarts.
    pub state_dir: Option<PathBuf>,
    /// How long the start has for `initialize`, `session/new` / `session/load`, and optional `session/set_model`.
    pub handshake_timeout: Duration,
}

impl Default for AntigravityOptions {
    fn default() -> AntigravityOptions {
        AntigravityOptions {
            program: default_program(),
            model: None,
            approvals: Approvals::AskHost,
            sandbox: Sandbox::Enabled,
            state_dir: None,
            handshake_timeout: Duration::from_secs(60),
        }
    }
}

impl AntigravityOptions {
    /// Why these options cannot start a session, if they cannot.
    pub fn refused(&self) -> Option<String> {
        if self.sandbox == Sandbox::Disabled && self.approvals != Approvals::AskHost {
            return Some(
                "a session with the sandbox disabled must have the host asked about approvals: refusing to run without --sandbox and with Approvals::Refuse"
                    .to_string(),
            );
        }
        None
    }
}

/// Locates `agy`. On Windows the installer places `agy.exe` in `%LOCALAPPDATA%\agy\bin\agy.exe` and may not yet be in the
/// active process PATH, so check PATH first and fall back to that install location.
pub fn default_program() -> PathBuf {
    #[cfg(windows)]
    {
        if let Some(path) = std::env::var_os("PATH") {
            for dir in std::env::split_paths(&path) {
                let exe = dir.join("agy.exe");
                if exe.is_file() {
                    return exe;
                }
                let cmd = dir.join("agy.cmd");
                if cmd.is_file() {
                    return cmd;
                }
            }
        }
        if let Some(local_app_data) = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()) {
            let installed = PathBuf::from(local_app_data).join("agy").join("bin").join("agy.exe");
            if installed.is_file() {
                return installed;
            }
        }
    }
    #[cfg(unix)]
    {
        if let Some(path) = std::env::var_os("PATH") {
            for dir in std::env::split_paths(&path) {
                let bin = dir.join("agy");
                if bin.is_file() {
                    return bin;
                }
            }
        }
        if let Some(home) = std::env::var_os("HOME").filter(|v| !v.is_empty()) {
            let installed = PathBuf::from(home).join(".local").join("bin").join("agy");
            if installed.is_file() {
                return installed;
            }
        }
    }
    PathBuf::from("agy")
}

// ---- the environment --------------------------------------------------------------------------------------------------

/// Variables passed to `agy acp`: an explicit allow-list modeled on the Codex backend (ADR 0020, ADR 0028).
/// No `ANTIGRAVITY_*`, `CLAUDE*`, or `GEMINI_*` variables are forwarded. When an account profile is installed, the
/// session is also given that profile's `--gemini-dir` and `--app-data-dir`, and `AGY_CLI_FORCE_FILE_TOKEN_STORAGE=1`,
/// so the login is a file in the profile folder rather than this computer's Gemini login.
const KEPT: [&str; 35] = [
    "PATH", "PATHEXT", "SYSTEMROOT", "SYSTEMDRIVE", "WINDIR", "COMSPEC", "USERPROFILE", "HOME", "HOMEDRIVE", "HOMEPATH", "APPDATA", "LOCALAPPDATA", "TEMP", "TMP", "TMPDIR", "PROGRAMDATA",
    "PROGRAMFILES", "PROGRAMFILES(X86)", "PROGRAMW6432", "COMMONPROGRAMFILES", "USERNAME", "USERDOMAIN", "COMPUTERNAME", "NUMBER_OF_PROCESSORS", "PROCESSOR_ARCHITECTURE", "OS", "LANG", "LC_ALL",
    "TZ", "SHELL", "HTTP_PROXY", "HTTPS_PROXY", "NO_PROXY", "SSL_CERT_FILE", "SSL_CERT_DIR",
];

#[derive(Debug, Default)]
pub struct Environment {
    pub kept: Vec<(OsString, OsString)>,
    /// Names only, never values: for debug logging.
    pub removed: Vec<String>,
}

pub fn environment<I: IntoIterator<Item = (OsString, OsString)>>(vars: I) -> Environment {
    let mut out = Environment::default();
    for (name, value) in vars {
        let upper = name.to_string_lossy().to_ascii_uppercase();
        if KEPT.contains(&upper.as_str()) && !crate::connections::secrets::is_connection_env_secret(&upper) {
            out.kept.push((name, value));
        } else {
            out.removed.push(name.to_string_lossy().into_owned());
        }
    }
    out
}

// ---- the arguments ----------------------------------------------------------------------------------------------------

/// Arguments for `agy`. Never passes `--dangerously-skip-permissions`.
pub fn arguments(options: &AntigravityOptions) -> Vec<String> {
    let mut args = vec!["acp".to_string(), "--process-per-session".to_string()];
    if options.sandbox == Sandbox::Enabled {
        args.push("--sandbox".to_string());
    }
    args
}

// ---- session id record ------------------------------------------------------------------------------------------------

/// Maps each Dream Command `session_id` to the UUID returned by `agy acp`'s `session/new`, stored in `acp-sessions.json`.
/// Written atomically via a temp file + rename. An existing unreadable file is an error and is never overwritten.
pub struct SessionRecord {
    file: PathBuf,
}

impl SessionRecord {
    pub fn new(dir: &Path) -> SessionRecord {
        SessionRecord { file: dir.join("acp-sessions.json") }
    }

    pub fn get(&self, session_id: &str) -> Result<Option<String>, String> {
        Ok(self.read()?.get(session_id).cloned())
    }

    pub fn put(&self, session_id: &str, acp_session_id: &str) -> Result<(), String> {
        let mut all = self.read()?;
        all.insert(session_id.to_string(), acp_session_id.to_string());
        if let Some(parent) = self.file.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("could not make the folder of the Antigravity session record: {e}"))?;
        }
        let temp = self.file.with_extension("json.part");
        let text = serde_json::to_string_pretty(&all).map_err(|e| e.to_string())?;
        std::fs::write(&temp, text).map_err(|e| format!("could not write the Antigravity session record: {e}"))?;
        std::fs::rename(&temp, &self.file).map_err(|e| format!("could not replace the Antigravity session record: {e}"))
    }

    fn read(&self) -> Result<BTreeMap<String, String>, String> {
        match std::fs::read_to_string(&self.file) {
            Ok(text) => serde_json::from_str(&text).map_err(|e| format!("the Antigravity session record {} is not readable ({e}); it was left as it is", self.file.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
            Err(e) => Err(format!("the Antigravity session record {} could not be read: {e}", self.file.display())),
        }
    }
}
