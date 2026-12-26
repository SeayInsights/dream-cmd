//! What it takes to start Claude for a session: the session id the CLI accepts, the arguments and the environment.
//! Pure: nothing here starts a process (ADR 0018).

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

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

/// Whose settings the CLI reads, in a folder the owner has chosen to trust. In a folder they have not, a session never reads
/// the folder's own settings, whichever this is (`setting_sources`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Settings {
    /// The owner's: their hooks (which Dream Studio relies on), their plugins and their MCP servers; in a trusted folder,
    /// the folder's own settings too.
    Owner,
    /// The folder's own only, if it is trusted, and no MCP servers of the owner's: for tests and measurements.
    Isolated,
}

/// The setting sources the CLI is told to read (`--setting-sources`): the owner decided (2026-11-24) that a session must not
/// automatically read the settings of a folder they have not chosen to trust, because `claude -p` skips the CLI's own trust
/// question and a folder's hooks, allow rules (the CLI ignored a folder's allow rule with `project` on 2.1.331, ADR 0018),
/// `apiKeyHelper`, environment and MCP servers then run with the owner's authority.
/// So in a folder that is not trusted the project and local sources are never read, and in a trusted one they are. Observed
/// on the real CLI (2.1.330): with no flag a folder's hook and its `.mcp.json` server both ran; with `user` or with an empty
/// value neither did; with `project` both did.
pub fn setting_sources(settings: Settings, trusted: bool) -> &'static str {
    match (settings, trusted) {
        (Settings::Owner, true) => "user,project,local",
        (Settings::Owner, false) => "user",
        (Settings::Isolated, true) => "project",
        (Settings::Isolated, false) => "",
    }
}

/// Whether the owner has chosen to trust this folder: it is on the list, by the folder itself and not by what it holds or
/// what holds it (a folder inside a trusted one is not trusted). Both sides are the folder the file system says they are, so
/// `..`, a link and a different spelling of the same folder cannot make one trusted that is not, or hide one that is. A folder
/// that cannot be found is not trusted. The list starts empty: nothing is trusted until the owner says so.
pub fn is_trusted(options: &ClaudeOptions, cwd: &Path) -> bool {
    let Ok(here) = std::fs::canonicalize(cwd) else { return false };
    options.trusted_folders.iter().filter_map(|f| std::fs::canonicalize(f).ok()).any(|f| f == here)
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
    /// What the owner wrote for the agent this session is, added to the CLI's own system prompt. `None` for a session that is no agent
    /// or an agent with nothing written.
    pub instructions: Option<String>,
    /// This is the resume of an agent's session: the CLI is told not to reuse the system prompt it recorded for the conversation
    /// (`--system-prompt-snapshot off`). By default it records the prompt once and sends that record on every resume, even when a later
    /// launch passes different text (seen with the CLI 2.1.331, ADR 0021 decision 8), so without this an edit of the instructions, or
    /// clearing them, would not reach a conversation that already has history. It is for an agent's session whether or not it has
    /// instructions now, and only for a resume: a new session records the prompt it is given.
    pub reread_instructions: bool,
    pub settings: Settings,
    pub approvals: Approvals,
    /// How long the CLI has to say whether a session can be resumed.
    pub probe_timeout: Duration,
    /// The folders the owner has chosen to trust: a session in one of them reads the folder's own settings. Empty by default.
    pub trusted_folders: Vec<PathBuf>,
}

impl Default for ClaudeOptions {
    fn default() -> ClaudeOptions {
        ClaudeOptions { program: PathBuf::from("claude"), model: None, instructions: None, reread_instructions: false, settings: Settings::Owner, approvals: Approvals::Refuse, probe_timeout: Duration::from_secs(30), trusted_folders: Vec::new() }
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

/// The arguments for the long-lived process. None of them loosens a check or stops the session being kept. `trusted` is
/// whether the owner has chosen to trust the session's folder (`is_trusted`): it decides which settings the CLI reads.
pub fn arguments(options: &ClaudeOptions, uuid: &str, mode: Mode, trusted: bool) -> Vec<String> {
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
    if let Some(text) = &options.instructions {
        // one argument with the text inside it, so a text that starts with - is not read as an option
        args.push(format!("--append-system-prompt={text}"));
    }
    if options.reread_instructions && mode == Mode::Resume {
        args.push("--system-prompt-snapshot".to_string());
        args.push("off".to_string());
    }
    args.push("--setting-sources".to_string());
    args.push(setting_sources(options.settings, trusted).to_string());
    if options.settings == Settings::Isolated {
        args.push("--strict-mcp-config".to_string());
    }
    match options.approvals {
        Approvals::Refuse => args.extend(["--permission-prompts", "none"].iter().map(|s| s.to_string())),
        Approvals::AskHost => {
            args.extend(["--permission-prompt-tool", "stdio"].iter().map(|s| s.to_string()));
            args.extend(["--settings", HOST_ASK_SETTINGS].iter().map(|s| s.to_string()));
        }
    }
    args
}

/// The settings the host gives the CLI itself (`--settings`) when the host decides the approvals (`Approvals::AskHost`): one
/// `PreToolUse` hook, for every tool, that says `ask`. The CLI decides a tool by its settings before it asks the host, and a hook
/// of the settings it reads that says `allow`, or a rule that allows the tool, took the question away: the host's gate never saw the
/// tool and the audit log never recorded it (ADR 0019, work order e65420ef). Seen on the real CLI (2.1.331): with this hook the
/// CLI asks the host about a tool that a hook of a trusted folder allows and about one that an allow rule names (and about `Read`,
/// which it runs without asking when no hook says otherwise); a hook that says `deny` still stops the tool and the host is not asked.
/// The gate's own rules then decide every tool, so a tool that is safe is allowed there and recorded. The hook is `echo` of the
/// answer, which the CLI runs in its shell. Not given when the CLI refuses what would prompt (`Approvals::Refuse`): a hook that says
/// `ask` there would refuse every tool.
pub const HOST_ASK_SETTINGS: &str = r#"{"hooks":{"PreToolUse":[{"matcher":"*","hooks":[{"type":"command","command":"echo '{\"hookSpecificOutput\":{\"hookEventName\":\"PreToolUse\",\"permissionDecision\":\"ask\",\"permissionDecisionReason\":\"the host decides\"}}'"}]}]}}"#;

/// The environment a backend is given, and the names (never the values) of what was taken out.
#[derive(Debug)]
pub struct Environment {
    pub kept: Vec<(OsString, OsString)>,
    pub removed: Vec<String>,
}

/// The variables a host sets to say "this is inside a Claude Code session": the sixteen the spike (ADR 0016) found set in
/// a child of Claude Code, and the families they belong to. Two more were seen set in the environment this app was started from, by a Claude Code host, on 2026-12-12
/// (`CLAUDE_CODE_HOST_HONORS_DEFAULT_TO_NO_IN_DIFF`, `CLAUDE_CODE_STARTER_READS_FOLDER_SETTINGS`; neither name occurs in the installed CLI, 2.1.331, so what a CLI does with them is not known), and they are removed by exact name and not as
/// the families `CLAUDE_CODE_HOST_*` and `CLAUDE_CODE_STARTER_*`: the CLI also reads other names of those families (`CLAUDE_CODE_HOST_CREDS_FILE`,
/// `CLAUDE_CODE_HOST_OWNED_CONFIG_DIR`, `CLAUDE_CODE_STARTER_MAY_HOLD_CONNECTOR_FILE`), and what they are is not established: its own strings call the first two supplied by the
/// application that started it, and it sets the third in the environments of its children. They are kept, as before this change, and a session of this app is passed them;
/// whether any is removed too is work order 9de0f913. The two names added here are the host's, like the sixteen, and are not passed on to a session of this app.
/// What the owner sets to configure the CLI (`CLAUDE_CONFIG_DIR`, `CLAUDE_CODE_OAUTH_TOKEN` from `claude setup-token`,
/// `CLAUDE_CODE_USE_BEDROCK`, `CLAUDE_CODE_GIT_BASH_PATH`) is not on the list and is kept: removing it would break a sign-in
/// or the Bash tool without a word. The list is exact names and prefixes, so a marker a later version adds passes until it
/// is added; an app started by the owner, and not from inside Claude Code, has none of them in any case.
const SESSION_MARKERS: [&str; 21] = [
    "CLAUDECODE",
    "CLAUDE_AGENT_SDK_VERSION",
    "CLAUDE_CODE_CHILD_SESSION",
    "CLAUDE_CODE_EMIT_STARTUP_TIMING",
    "CLAUDE_CODE_ENABLE_SDK_FILE_CHECKPOINTING",
    "CLAUDE_CODE_ENABLE_TASKS",
    "CLAUDE_CODE_ENTRYPOINT",
    "CLAUDE_CODE_EXECPATH",
    "CLAUDE_CODE_HOST_CREDS_FILE",
    "CLAUDE_CODE_HOST_HONORS_DEFAULT_TO_NO_IN_DIFF",
    "CLAUDE_CODE_HOST_OWNED_CONFIG_DIR",
    "CLAUDE_CODE_MESSAGING_SOCKET",
    "CLAUDE_CODE_MESSAGING_TOKEN",
    "CLAUDE_CODE_QUESTION_PREVIEW_FORMAT",
    "CLAUDE_CODE_SESSION_ATTENDED",
    "CLAUDE_CODE_SESSION_ID",
    "CLAUDE_CODE_STARTER_MAY_HOLD_CONNECTOR_FILE",
    "CLAUDE_CODE_STARTER_READS_FOLDER_SETTINGS",
    "CLAUDE_CODE_STARTUP_FAILURE_RESULTS",
    "CLAUDE_EFFORT",
    "CLAUDE_PID",
];
const SESSION_MARKER_PREFIXES: [&str; 4] = ["CLAUDE_AGENT_SDK_", "CLAUDE_CODE_SESSION_", "CLAUDE_CODE_MESSAGING_", "CLAUDE_CODE_CHILD_"];

fn is_session_marker(upper: &str) -> bool {
    SESSION_MARKERS.contains(&upper) || SESSION_MARKER_PREFIXES.iter().any(|p| upper.starts_with(p))
}

/// The parent's environment without the markers of a host (above), in any case. Everything else is kept, including the
/// owner's own API key or login settings, which are what the CLI would use in the owner's terminal.
pub fn scrub_environment<I: IntoIterator<Item = (OsString, OsString)>>(vars: I) -> Environment {
    let mut kept = Vec::new();
    let mut removed = Vec::new();
    for (name, value) in vars {
        let text = name.to_string_lossy();
        let upper = text.to_uppercase();
        if is_session_marker(&upper) || crate::connections::secrets::is_connection_env_secret(&upper) {
            removed.push(text.into_owned());
        } else {
            kept.push((name, value));
        }
    }
    removed.sort();
    Environment { kept, removed }
}

#[cfg(test)]
mod env_tests {
    use super::*;

    #[test]
    fn host_creds_config_and_connector_markers_are_scrubbed() {
        let vars = vec![
            (OsString::from("CLAUDE_CODE_HOST_CREDS_FILE"), OsString::from("/tmp/creds")),
            (OsString::from("CLAUDE_CODE_HOST_OWNED_CONFIG_DIR"), OsString::from("/tmp/cfg")),
            (OsString::from("CLAUDE_CODE_STARTER_MAY_HOLD_CONNECTOR_FILE"), OsString::from("1")),
            (OsString::from("PATH"), OsString::from("/usr/bin")),
        ];
        let env = scrub_environment(vars);
        assert_eq!(env.kept, vec![(OsString::from("PATH"), OsString::from("/usr/bin"))]);
        assert_eq!(
            env.removed,
            vec![
                "CLAUDE_CODE_HOST_CREDS_FILE",
                "CLAUDE_CODE_HOST_OWNED_CONFIG_DIR",
                "CLAUDE_CODE_STARTER_MAY_HOLD_CONNECTOR_FILE",
            ]
        );
    }

    #[test]
    fn multiline_and_special_instructions_stay_one_argument_under_ask_host_and_trust() {
        let dir = std::env::temp_dir().join(format!("dc_trust_test_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let long_instructions = format!("--leading-dash\nLine 2 \"quoted\" & $VAR\n{}", "x".repeat(7900));
        let mut options = ClaudeOptions {
            program: PathBuf::from("claude"),
            model: Some("haiku".to_string()),
            approvals: Approvals::AskHost,
            settings: Settings::Owner,
            trusted_folders: Vec::new(),
            probe_timeout: Duration::from_secs(5),
            instructions: Some(long_instructions.clone()),
            reread_instructions: true,
        };

        // Untrusted folder: only "user" settings, AskHost hook present, instructions preserved whole in one arg.
        assert!(!is_trusted(&options, &dir));
        let args = arguments(&options, "uuid-1", Mode::Resume, false);
        assert!(args.contains(&format!("--append-system-prompt={long_instructions}")));
        assert!(args.windows(2).any(|w| w == ["--system-prompt-snapshot", "off"]));
        assert!(args.windows(2).any(|w| w == ["--setting-sources", "user"]));
        assert!(args.windows(2).any(|w| w == ["--permission-prompt-tool", "stdio"]));

        // Trusted folder: "user,project,local"
        options.trusted_folders.push(dir.clone());
        assert!(is_trusted(&options, &dir));
        let trusted_args = arguments(&options, "uuid-1", Mode::New, true);
        assert!(trusted_args.windows(2).any(|w| w == ["--setting-sources", "user,project,local"]));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
