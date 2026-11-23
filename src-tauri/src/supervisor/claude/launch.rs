//! What it takes to start Claude for a session: the session id the CLI accepts, the arguments and the environment.
//! Pure: nothing here starts a process (ADR 0018).

use std::ffi::OsString;
use std::path::PathBuf;

use sha2::{Digest, Sha256};

/// How a session's tools are decided when the owner's settings do not decide them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Approvals {
    /// Nothing that would prompt runs: the CLI refuses it itself (`--permission-prompts none`). The default: a session
    /// nobody is watching cannot be waiting for an answer, and it fails closed.
    Refuse,
    /// The CLI asks this host, over the stream, and waits for the answer (`--permission-prompt-tool stdio`).
    AskHost,
}

/// Whose settings the CLI reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Settings {
    /// The owner's: their hooks (which Dream Studio relies on), their plugins and their MCP servers.
    Owner,
    /// The project's only, and no MCP servers: for tests and measurements.
    Isolated,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    New,
    Resume,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClaudeOptions {
    /// The program to start. `claude`, found on the PATH, unless a test or the owner says where it is.
    pub program: PathBuf,
    pub model: Option<String>,
    pub settings: Settings,
    pub approvals: Approvals,
}

impl Default for ClaudeOptions {
    fn default() -> ClaudeOptions {
        ClaudeOptions { program: PathBuf::from("claude"), model: None, settings: Settings::Owner, approvals: Approvals::Refuse }
    }
}

impl ClaudeOptions {
    /// The defaults with a model. A model is a name: it cannot be given in a form the CLI would read as an option.
    pub fn with_model(model: &str) -> Result<ClaudeOptions, String> {
        let ok = !model.is_empty()
            && model.len() <= 128
            && !model.starts_with('-')
            && model.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b':' | b'[' | b']' | b'/'));
        if !ok {
            return Err(format!("{model:?} is not a model name: 1 to 128 letters, digits and . - _ : [ ] /, not starting with -"));
        }
        Ok(ClaudeOptions { model: Some(model.to_string()), ..ClaudeOptions::default() })
    }
}

/// The id the CLI is given for a session: the same for the same name, so a resumed session finds its history without
/// anything stored, and a UUID, which is all `--session-id` takes. Changing it orphans every session that exists.
pub fn session_uuid(session_name: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"dream-command/claude-session/v1/");
    hasher.update(session_name.as_bytes());
    let digest = hasher.finalize();
    let mut b = [0u8; 16];
    b.copy_from_slice(&digest[..16]);
    b[6] = (b[6] & 0x0F) | 0x40;
    b[8] = (b[8] & 0x3F) | 0x80;
    let hex: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!("{}-{}-{}-{}-{}", &hex[0..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..32])
}

/// The arguments for the long-lived process. None of them loosens a check or stops the session being kept.
pub fn arguments(options: &ClaudeOptions, uuid: &str, mode: Mode) -> Vec<String> {
    let mut args: Vec<String> = ["-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose", "--include-partial-messages"].iter().map(|s| s.to_string()).collect();
    args.push(match mode {
        Mode::New => "--session-id".to_string(),
        Mode::Resume => "--resume".to_string(),
    });
    args.push(uuid.to_string());
    if let Some(model) = &options.model {
        args.push("--model".to_string());
        args.push(model.clone());
    }
    if options.settings == Settings::Isolated {
        args.extend(["--setting-sources", "project", "--strict-mcp-config"].iter().map(|s| s.to_string()));
    }
    match options.approvals {
        Approvals::Refuse => args.extend(["--permission-prompts", "none"].iter().map(|s| s.to_string())),
        Approvals::AskHost => args.extend(["--permission-prompt-tool", "stdio"].iter().map(|s| s.to_string())),
    }
    args
}

/// The environment a backend is given, and the names (never the values) of what was taken out.
#[derive(Debug)]
pub struct Environment {
    pub kept: Vec<(OsString, OsString)>,
    pub removed: Vec<String>,
}

/// The parent's environment without the variables that say "this is inside a Claude Code session" (every name that
/// begins with CLAUDE, in any case, except `CLAUDE_CONFIG_DIR`, which says where the owner's configuration is). A CLI
/// started with them behaves as a child of that session (ADR 0016). The rest is kept: the owner's own API key or login
/// settings, if any, are what the CLI would use in the owner's terminal, and this is not the place to change that.
pub fn scrub_environment<I: IntoIterator<Item = (OsString, OsString)>>(vars: I) -> Environment {
    let mut kept = Vec::new();
    let mut removed = Vec::new();
    for (name, value) in vars {
        let text = name.to_string_lossy();
        let upper = text.to_uppercase();
        if upper.starts_with("CLAUDE") && upper != "CLAUDE_CONFIG_DIR" {
            removed.push(text.into_owned());
        } else {
            kept.push((name, value));
        }
    }
    removed.sort();
    Environment { kept, removed }
}
