//! What a Codex start is made of: the program, its arguments, the environment it is given, the model, and the record that
//! keeps a session's Codex thread (ADR 0009, ADR 0020).

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// How approvals reach the owner (the same two words the Claude backend uses, said in Codex's terms).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Approvals {
    /// Nothing is put to the owner: Codex is started with the policy `never` and a read-only sandbox, so what needs an
    /// approval is refused by Codex itself and nothing escapes the sandbox.
    Refuse,
    /// Codex is started with the policy `untrusted` and a read-only sandbox: every command it does not itself know to be
    /// safe to read, and every file change, comes to this host as an approval request, for the gate and the owner.
    AskHost,
}

impl Approvals {
    pub fn policy(self) -> &'static str {
        match self {
            Approvals::Refuse => "never",
            Approvals::AskHost => "untrusted",
        }
    }
}

/// What surrounds a command Codex runs (the `sandbox` of `thread/start`). Work order 76d12400: on the machine where Codex's
/// Windows sandbox was measured, a command the owner allowed did not run under any sandbox Codex offers, in the app or in
/// `codex exec` (ADR 0020, finding 13), so there is a way to start without one, and it is the owner's to choose.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Sandbox {
    /// `read-only`: what the gate allows is done by a request Codex made, not by a wider sandbox. The default.
    #[default]
    ReadOnly,
    /// `danger-full-access`: no sandbox. A command the owner (or a rule) allows runs with the owner's own rights, and what
    /// the server judges safe runs with them too, so the gate's answer is the only control on a command. It is allowed only
    /// together with `Approvals::AskHost`: with `Refuse` (the policy `never`) nothing would be asked and anything would run.
    FullAccess,
}

impl Sandbox {
    pub fn word(self) -> &'static str {
        match self {
            Sandbox::ReadOnly => "read-only",
            Sandbox::FullAccess => "danger-full-access",
        }
    }
}

/// Which of the owner's MCP servers a session starts. Each one the owner has configured is a process of its own (about 368 MiB
/// more for twelve, ADR 0016), and a session should have the tools it is meant to have, not whatever the owner added last.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum McpServers {
    /// Every server named in the owner's `config.toml` is switched off for the session.
    None,
    /// The owner's servers start as they do for the owner.
    Inherit,
}

#[derive(Debug, Clone)]
pub struct CodexOptions {
    pub program: PathBuf,
    /// The model of every session. `None`: the first model the server lists as the default for this account (`model/list`),
    /// named explicitly, because the owner's configured default may be one the account is refused (ADR 0016).
    pub model: Option<String>,
    pub approvals: Approvals,
    /// The sandbox of every session. `Sandbox::ReadOnly` unless the owner chose otherwise.
    pub sandbox: Sandbox,
    pub mcp_servers: McpServers,
    /// Where the record of which Codex thread belongs to which session is kept (a folder of the app's own). `None`: the
    /// record is not kept, and a session cannot be resumed after its process ended.
    pub state_dir: Option<PathBuf>,
    /// How long the start has for the server to answer `initialize`, `thread/start` and `model/list`.
    pub handshake_timeout: Duration,
}

impl Default for CodexOptions {
    fn default() -> CodexOptions {
        CodexOptions {
            program: default_program(),
            model: None,
            approvals: Approvals::AskHost,
            sandbox: Sandbox::ReadOnly,
            mcp_servers: McpServers::None,
            state_dir: None,
            handshake_timeout: Duration::from_secs(60),
        }
    }
}

impl CodexOptions {
    /// Why these options cannot start a session, if they cannot: no sandbox with nobody asked.
    pub fn refused(&self) -> Option<String> {
        if self.sandbox == Sandbox::FullAccess && self.approvals != Approvals::AskHost {
            return Some("a session with no sandbox must have the host asked about approvals: full access is allowed only together with asking the host (the policy `untrusted`), because with the policy `never` nothing would be asked and any command would run".to_string());
        }
        None
    }
}

/// The program that is `codex`. On Windows the npm package puts a `codex.cmd` shim on the path that runs node, which runs the
/// native program: the native one is used when it is where the package puts it, since the shim adds a process (ADR 0016).
pub fn default_program() -> PathBuf {
    #[cfg(windows)]
    {
        if let Some(path) = std::env::var_os("PATH") {
            for dir in std::env::split_paths(&path) {
                if dir.join("codex.cmd").is_file() {
                    let native = dir.join("node_modules").join("@openai").join("codex").join("node_modules").join("@openai").join("codex-win32-x64").join("vendor").join("x86_64-pc-windows-msvc").join("bin").join("codex.exe");
                    if native.is_file() {
                        return native;
                    }
                    return dir.join("codex.cmd");
                }
            }
        }
    }
    PathBuf::from("codex")
}

// ---- the environment --------------------------------------------------------------------------------------------------

/// The variables a Codex process is given. A list of what it is given and not of what it is denied: whatever the app was
/// started with that is not named here (an API key, a token, a marker of another tool) never reaches the agent. Codex signs
/// in by its own login in its own folder (`CODEX_HOME`); this host never passes a vendor key or token (ADR 0009).
const KEPT: [&str; 36] = [
    "PATH", "PATHEXT", "SYSTEMROOT", "SYSTEMDRIVE", "WINDIR", "COMSPEC", "USERPROFILE", "HOME", "HOMEDRIVE", "HOMEPATH", "APPDATA", "LOCALAPPDATA", "TEMP", "TMP", "TMPDIR", "PROGRAMDATA",
    "PROGRAMFILES", "PROGRAMFILES(X86)", "PROGRAMW6432", "COMMONPROGRAMFILES", "USERNAME", "USERDOMAIN", "COMPUTERNAME", "NUMBER_OF_PROCESSORS", "PROCESSOR_ARCHITECTURE", "OS", "LANG", "LC_ALL",
    "TZ", "SHELL", "CODEX_HOME", "HTTP_PROXY", "HTTPS_PROXY", "NO_PROXY", "SSL_CERT_FILE", "SSL_CERT_DIR",
];

#[derive(Debug, Default)]
pub struct Environment {
    pub kept: Vec<(OsString, OsString)>,
    /// Names only, never values: for a line in the debug log.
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

// ---- the arguments ------------------------------------------------------------------------------------------------------

pub fn arguments(options: &CodexOptions, configured_servers: &[String]) -> Vec<String> {
    let mut args = vec!["app-server".to_string()];
    if options.mcp_servers == McpServers::None {
        for name in configured_servers {
            args.push("-c".to_string());
            args.push(format!("mcp_servers.{name}.enabled=false"));
        }
    }
    args
}

/// Converts Dream Command's `--mcp-config` JSON into Codex `-c mcp_servers.<name>.*` overrides so Codex sessions
/// reach the same MCP gateway and approved connection tools without writing `config.toml`.
pub fn mcp_server_overrides(mcp_config_json: &str) -> Vec<String> {
    let Ok(doc) = serde_json::from_str::<serde_json::Value>(mcp_config_json) else {
        return Vec::new();
    };
    let Some(servers) = doc.get("mcpServers").and_then(|v| v.as_object()) else {
        return Vec::new();
    };
    let mut args = Vec::new();
    for (raw_name, cfg) in servers {
        let name: String = raw_name
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() || c == '_' { c } else { '_' })
            .collect();
        if name.is_empty() {
            continue;
        }
        if let Some(url) = cfg.get("url").and_then(|v| v.as_str()) {
            args.push("-c".to_string());
            args.push(format!("mcp_servers.{name}.url={url:?}"));
        }
        if let Some(auth) = cfg.pointer("/headers/Authorization").and_then(|v| v.as_str()) {
            if let Some(var) = auth.strip_prefix("Bearer ${").and_then(|s| s.strip_suffix('}')) {
                args.push("-c".to_string());
                args.push(format!("mcp_servers.{name}.bearer_token_env_var={var:?}"));
            }
        }
    }
    args
}

/// The names of the MCP servers a `config.toml` configures: the tables `[mcp_servers.NAME]` and `[mcp_servers.NAME.env]`
/// and so on. Only a name made of letters, digits, `-` and `_` is returned (one with anything else is not switched off by
/// name here, and the start is refused saying so), so that a name is never made into part of an argument by a config file's
/// own words. The file is read as TOML, so a comment, a quoted name, spaces in a header and a dotted key all name a server;
/// a file that is not TOML is refused, not read as naming none: a server that stays on without a word is what this is for.
pub fn mcp_server_names(config_toml: &str) -> Result<Vec<String>, String> {
    let table: toml::Table = config_toml.parse().map_err(|e| format!("the Codex configuration is not valid TOML ({e}), so the MCP servers it names cannot be switched off for a session"))?;
    let Some(servers) = table.get("mcp_servers") else { return Ok(Vec::new()) };
    let servers = servers.as_table().ok_or("`mcp_servers` in the Codex configuration is not a table, so the MCP servers it names cannot be switched off for a session")?;
    let mut names: Vec<String> = Vec::new();
    for name in servers.keys() {
        if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
            return Err(format!("the MCP server {name:?} in the Codex configuration has a name that cannot be switched off by name: rename it, or start the session with its MCP servers inherited"));
        }
        names.push(name.clone());
    }
    names.sort();
    Ok(names)
}

/// The folder of the owner's Codex configuration: `CODEX_HOME`, or `.codex` in the home folder.
pub fn codex_home(vars: &dyn Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    if let Some(home) = vars("CODEX_HOME").filter(|h| !h.is_empty()) {
        return Some(PathBuf::from(home));
    }
    let home = vars("USERPROFILE").or_else(|| vars("HOME"))?;
    Some(Path::new(&home).join(".codex"))
}

// ---- which Codex thread is a session's -----------------------------------------------------------------------------------

/// The record of the thread of each session. A thread's id is made by the server, so the session's name cannot be it; the
/// record is a small file of the app's own, written whole and moved into place, and read back as it is or not at all.
pub struct ThreadRecord {
    file: PathBuf,
}

impl ThreadRecord {
    pub fn new(dir: &Path) -> ThreadRecord {
        ThreadRecord { file: dir.join("threads.json") }
    }

    pub fn get(&self, session_id: &str) -> Result<Option<String>, String> {
        Ok(self.read()?.get(session_id).cloned())
    }

    pub fn put(&self, session_id: &str, thread_id: &str) -> Result<(), String> {
        let mut all = self.read()?;
        all.insert(session_id.to_string(), thread_id.to_string());
        if let Some(parent) = self.file.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("could not make the folder of the thread record: {e}"))?;
        }
        let temp = self.file.with_extension("json.part");
        let text = serde_json::to_string_pretty(&all).map_err(|e| e.to_string())?;
        std::fs::write(&temp, text).map_err(|e| format!("could not write the thread record: {e}"))?;
        std::fs::rename(&temp, &self.file).map_err(|e| format!("could not replace the thread record: {e}"))
    }

    /// A file that is not there is an empty record; one that is there and cannot be read is an error, not an empty record
    /// (a session would be started again and its conversation quietly replaced by an empty one).
    fn read(&self) -> Result<BTreeMap<String, String>, String> {
        match std::fs::read_to_string(&self.file) {
            Ok(text) => serde_json::from_str(&text).map_err(|e| format!("the thread record {} is not readable ({e}); it was left as it is", self.file.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
            Err(e) => Err(format!("the thread record {} could not be read: {e}", self.file.display())),
        }
    }
}
