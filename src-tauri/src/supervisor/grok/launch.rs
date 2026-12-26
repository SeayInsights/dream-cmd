//! What a Grok (`grok agent stdio`) start is made of: the program, its arguments, the environment allow-list,
//! and the record mapping Dream Command session ids to Grok ACP session ids (ADR 0009, ADR 0027).

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::gate::policy::Decision;
use crate::supervisor::backend::StartSpec;

/// How tool approvals reach the owner (the same two words the Claude backend uses).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Approvals {
    /// Nothing is put to the owner: every `session/request_permission` is answered `reject_once`.
    Refuse,
    /// Every `session/request_permission` is put to this host's approval gate and owner.
    #[default]
    AskHost,
}

#[derive(Clone)]
pub struct GrokOptions {
    pub program: PathBuf,
    /// The default model when the agent or caller names none. `None`: keep the server's own default.
    pub model: Option<String>,
    pub approvals: Approvals,
    /// Where `grok-sessions.json` is kept. `None`: a session cannot be resumed across process restarts.
    pub state_dir: Option<PathBuf>,
    /// How long the start has for `initialize`, `session/new` or `session/load`, and `session/set_config_option`.
    pub handshake_timeout: Duration,
    /// When true, `grok models` must say the CLI is signed in before the session process starts.
    /// Tests leave this off so the stand-in is not asked. The app turns it on.
    pub check_sign_in: bool,
    /// Arguments placed before the `agent` subcommand, from a gate preview. `None` adds none.
    pub holds: Option<Arc<dyn Fn(&StartSpec) -> Vec<String> + Send + Sync>>,
    /// The account profile id whose sign-in probe succeeded. Another profile is checked again.
    signed_in_for: Arc<Mutex<Option<String>>>,
}

impl std::fmt::Debug for GrokOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GrokOptions")
            .field("program", &self.program)
            .field("model", &self.model)
            .field("approvals", &self.approvals)
            .field("state_dir", &self.state_dir)
            .field("handshake_timeout", &self.handshake_timeout)
            .field("check_sign_in", &self.check_sign_in)
            .field("holds", &self.holds.as_ref().map(|_| "set"))
            .finish()
    }
}

impl Default for GrokOptions {
    fn default() -> GrokOptions {
        GrokOptions {
            program: default_program(),
            model: None,
            approvals: Approvals::AskHost,
            state_dir: None,
            handshake_timeout: Duration::from_secs(60),
            check_sign_in: false,
            holds: None,
            signed_in_for: Arc::new(Mutex::new(None)),
        }
    }
}

impl GrokOptions {
    /// True when a previous probe in this factory already saw a signed-in CLI for the active account profile.
    pub fn sign_in_cached(&self) -> bool {
        let active = crate::profiles::active_id();
        self.signed_in_for.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).as_deref() == Some(active.as_str())
    }

    pub fn remember_signed_in(&self) {
        *self.signed_in_for.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(crate::profiles::active_id());
    }

    /// Starts from the defaults, then applies `edit`. Use this outside this module: the sign-in cache is not a field a caller sets.
    pub fn with_defaults(edit: impl FnOnce(&mut Self)) -> Self {
        let mut options = Self::default();
        edit(&mut options);
        options
    }
}

/// Locates `grok`. The installer places `grok.exe` in `%USERPROFILE%\.grok\bin` and does not put it on `PATH`.
pub fn default_program() -> PathBuf {
    #[cfg(windows)]
    {
        if let Some(path) = std::env::var_os("PATH") {
            for dir in std::env::split_paths(&path) {
                let exe = dir.join("grok.exe");
                if exe.is_file() {
                    return exe;
                }
                let cmd = dir.join("grok.cmd");
                if cmd.is_file() {
                    return cmd;
                }
            }
        }
        if let Some(profile) = std::env::var_os("USERPROFILE").filter(|v| !v.is_empty()) {
            let installed = PathBuf::from(profile).join(".grok").join("bin").join("grok.exe");
            if installed.is_file() {
                return installed;
            }
        }
    }
    #[cfg(unix)]
    {
        if let Some(path) = std::env::var_os("PATH") {
            for dir in std::env::split_paths(&path) {
                let bin = dir.join("grok");
                if bin.is_file() {
                    return bin;
                }
            }
        }
        if let Some(home) = std::env::var_os("HOME").filter(|v| !v.is_empty()) {
            let installed = PathBuf::from(home).join(".grok").join("bin").join("grok");
            if installed.is_file() {
                return installed;
            }
        }
    }
    PathBuf::from("grok")
}

// ---- the environment --------------------------------------------------------------------------------------------------

/// Variables passed to `grok`. No `GROK_*`, `XAI_*`, `CLAUDE*`, or `GEMINI_*` variables are forwarded.
/// The CLI authenticates from its own files under the user profile.
const KEPT: [&str; 35] = [
    "PATH", "PATHEXT", "SYSTEMROOT", "SYSTEMDRIVE", "WINDIR", "COMSPEC", "USERPROFILE", "HOME", "HOMEDRIVE", "HOMEPATH", "APPDATA", "LOCALAPPDATA", "TEMP", "TMP", "TMPDIR", "PROGRAMDATA",
    "PROGRAMFILES", "PROGRAMFILES(X86)", "PROGRAMW6432", "COMMONPROGRAMFILES", "USERNAME", "USERDOMAIN", "COMPUTERNAME", "NUMBER_OF_PROCESSORS", "PROCESSOR_ARCHITECTURE", "OS", "LANG", "LC_ALL",
    "TZ", "SHELL", "HTTP_PROXY", "HTTPS_PROXY", "NO_PROXY", "SSL_CERT_FILE", "SSL_CERT_DIR",
];

#[derive(Debug, Default)]
pub struct Environment {
    pub kept: Vec<(OsString, OsString)>,
    /// Names only, never values.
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

/// Arguments for `grok`. `--permission-mode default` is forced so a user config cannot turn on always-approve.
/// Never passes `--always-approve`, `--yolo`, or `--sandbox`. `--no-subagents` keeps a child from acting on a
/// path this host does not see. `--no-leader` keeps the session in this process, where the permission flags apply.
/// `holds` are flag pairs placed before the `agent` subcommand (a `--deny` rule only applies there).
pub fn arguments(holds: &[String]) -> Vec<String> {
    let mut args = vec!["--permission-mode".to_string(), "default".to_string(), "--no-subagents".to_string()];
    let mut hold = holds.iter();
    while let Some(flag) = hold.next() {
        let banned = flag == "--always-approve" || flag == "--yolo" || flag == "--sandbox" || flag.starts_with("--permission-mode");
        if banned {
            if flag == "--sandbox" || flag.starts_with("--permission-mode") {
                let _ = hold.next();
            }
            continue;
        }
        args.push(flag.clone());
    }
    args.extend(["agent".to_string(), "--no-leader".to_string(), "stdio".to_string()]);
    args
}

/// What the 2026-12-22 measurement of Grok 1.0.116 showed about tools that can finish without asking.
/// `None` means that prompt was not seen to run the tool, so an Ask is left to the live gate.
/// A Deny is always turned into a CLI flag. An Ask on a read or a web search is turned into a flag
/// when that tool was seen to finish without `session/request_permission`.
/// An Ask on a shell command is closed the same way as a Deny: Grok 1.0.116 does not ask about one.
#[derive(Debug, Clone, Copy)]
pub struct SilentFacts {
    pub read_asks: Option<bool>,
    pub web_asks: Option<bool>,
    /// `echo` finished without `session/request_permission`. The shell is still closed on Ask,
    /// because denying only `echo` would leave every other command open.
    pub echo_asks: Option<bool>,
}

/// Updated when a measurement note records a new fact. Do not set these from the guide alone.
/// 2026-12-22, Grok 1.0.116, `--permission-mode default`: `read_file`, `run_terminal_command` (`echo`),
/// and `search` each finished a turn without `session/request_permission`.
pub fn silent_facts() -> SilentFacts {
    SilentFacts { read_asks: Some(false), web_asks: Some(false), echo_asks: Some(false) }
}

fn block_silent(decision: Decision, asks: Option<bool>) -> bool {
    match decision {
        Decision::Deny => true,
        Decision::Ask => asks == Some(false),
        Decision::Allow => false,
    }
}

/// CLI flags that stop a tool the live gate will never see. Flags are fixed when the process starts.
pub fn hold_arguments(decide: impl Fn(&str) -> Decision) -> Vec<String> {
    let facts = silent_facts();
    let mut args = Vec::new();
    let mut disallowed: Vec<&str> = Vec::new();
    if block_silent(decide("Read"), facts.read_asks) {
        disallowed.extend(["read_file", "list_dir", "grep", "glob"]);
        args.push("--deny".to_string());
        args.push("Read(**)".to_string());
        args.push("--deny".to_string());
        args.push("Grep(**)".to_string());
    }
    if block_silent(decide("WebSearch"), facts.web_asks) {
        args.push("--disable-web-search".to_string());
        disallowed.extend(["web_search", "web_fetch", "search"]);
    }
    match decide("Bash") {
        // Ask is the same flags as Deny. The CLI does not send session/request_permission for a shell command.
        Decision::Deny | Decision::Ask => {
            disallowed.extend(["bash", "shell", "run_terminal_command"]);
            args.push("--deny".to_string());
            args.push("Bash(*)".to_string());
        }
        Decision::Allow => {}
    }
    if !disallowed.is_empty() {
        args.push("--disallowed-tools".to_string());
        args.push(disallowed.join(","));
    }
    args
}

/// Model ids from `grok models`. A line `* grok-4.7 (default)` or `- grok-4.6` contributes the id.
/// Anything else is ignored. Empty when the text has no such line.
pub fn parse_models(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        let rest = trimmed.strip_prefix('*').or_else(|| trimmed.strip_prefix('-')).unwrap_or("").trim();
        let id = rest.split_whitespace().next().unwrap_or("");
        if id.starts_with("grok-") && !out.iter().any(|have| have == id) {
            out.push(id.to_string());
        }
    }
    out
}

/// The ids `grok models` printed for Grok 1.0.116, used when the CLI is missing or the probe fails.
pub fn fallback_models() -> Vec<String> {
    ["grok-4.7", "grok-4.7-build-fast", "grok-4.6", "grok-4.5"].into_iter().map(str::to_string).collect()
}

/// True when `grok models` stdout says the CLI is signed in. "not logged" is rejected before "logged in" is accepted.
pub fn signed_in_text(stdout: &str, exit_code: i32) -> bool {
    let lower = stdout.to_ascii_lowercase();
    exit_code == 0 && lower.contains("logged in") && !lower.contains("not logged")
}

/// Runs `program` with `args` and the allow-listed environment. Returns `(exit code, stdout)`.
/// Stderr is discarded. A timeout kills the process.
pub fn capture(program: &Path, args: &[&str], kept: &[(OsString, OsString)], timeout: Duration) -> Result<(i32, String), String> {
    let mut command = Command::new(program);
    command.args(args).env_clear().envs(kept.iter().map(|(k, v)| (k, v))).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    let mut child = command.spawn().map_err(|e| format!("could not run {}: {e}", program.display()))?;
    let mut stdout = child.stdout.take();
    let reader = std::thread::spawn(move || {
        let mut text = String::new();
        if let Some(out) = stdout.as_mut() {
            let _ = out.read_to_string(&mut text);
        }
        text
    });
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if started.elapsed() > timeout => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("{} did not finish within {}s", program.display(), timeout.as_secs()));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(e) => return Err(e.to_string()),
        }
    };
    let text = reader.join().unwrap_or_default();
    Ok((status.code().unwrap_or(1), text))
}

// ---- session id record ------------------------------------------------------------------------------------------------

/// Maps each Dream Command `session_id` to the id `session/new` returned, in `grok-sessions.json`.
pub struct SessionRecord {
    file: PathBuf,
}

impl SessionRecord {
    pub fn new(dir: &Path) -> SessionRecord {
        SessionRecord { file: dir.join("grok-sessions.json") }
    }

    pub fn get(&self, session_id: &str) -> Result<Option<String>, String> {
        Ok(self.read()?.get(session_id).cloned())
    }

    pub fn put(&self, session_id: &str, acp_session_id: &str) -> Result<(), String> {
        let mut all = self.read()?;
        all.insert(session_id.to_string(), acp_session_id.to_string());
        if let Some(parent) = self.file.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("could not make the folder of the Grok session record: {e}"))?;
        }
        let temp = self.file.with_extension("json.part");
        let text = serde_json::to_string_pretty(&all).map_err(|e| e.to_string())?;
        std::fs::write(&temp, text).map_err(|e| format!("could not write the Grok session record: {e}"))?;
        std::fs::rename(&temp, &self.file).map_err(|e| format!("could not replace the Grok session record: {e}"))
    }

    fn read(&self) -> Result<BTreeMap<String, String>, String> {
        match std::fs::read_to_string(&self.file) {
            Ok(text) => serde_json::from_str(&text).map_err(|e| format!("the Grok session record {} is not readable ({e}); it was left as it is", self.file.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(BTreeMap::new()),
            Err(e) => Err(format!("the Grok session record {} could not be read: {e}", self.file.display())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_models_reads_the_lines_grok_models_printed() {
        let text = "You are logged in with grok.com.\n\nDefault model: grok-4.7\n\nAvailable models:\n  * grok-4.7 (default)\n  - grok-4.7-build-fast\n  - grok-4.6\n  - grok-4.5\n";
        assert_eq!(parse_models(text), vec!["grok-4.7", "grok-4.7-build-fast", "grok-4.6", "grok-4.5"]);
        assert!(parse_models("no models here").is_empty());
    }

    #[test]
    fn signed_in_text_rejects_the_negative_phrase() {
        assert!(signed_in_text("You are logged in with grok.com.\n", 0));
        assert!(!signed_in_text("You are not logged in.\n", 0));
        assert!(!signed_in_text("You are logged in with grok.com.\n", 1));
    }

    #[test]
    fn arguments_force_default_mode_and_drop_yolo() {
        let args = arguments(&["--always-approve".into(), "--sandbox".into(), "workspace".into(), "--deny".into(), "Read(**)".into()]);
        assert_eq!(args.first().map(String::as_str), Some("--permission-mode"));
        assert!(args.windows(2).any(|w| w[0] == "--permission-mode" && w[1] == "default"));
        assert!(args.iter().any(|a| a == "--deny"));
        assert!(args.iter().any(|a| a == "Read(**)"));
        assert!(!args.iter().any(|a| a.contains("always-approve") || a.contains("yolo") || a == "--sandbox" || a == "workspace"));
        let agent = args.iter().position(|a| a == "agent").unwrap();
        assert!(args.iter().position(|a| a == "--permission-mode").unwrap() < agent);
    }

    #[test]
    fn a_deny_and_a_silent_ask_become_flags_and_an_allow_does_not() {
        let denied = hold_arguments(|tool| if tool == "WebSearch" { Decision::Deny } else { Decision::Allow });
        assert!(denied.iter().any(|flag| flag == "--disable-web-search"), "{denied:?}");
        let asked = hold_arguments(|_| Decision::Ask);
        assert!(asked.iter().any(|flag| flag == "--disable-web-search"), "{asked:?}");
        assert!(asked.iter().any(|flag| flag == "Read(**)"), "{asked:?}");
        assert!(asked.iter().any(|flag| flag == "Bash(*)"), "{asked:?}");
        assert!(!asked.iter().any(|flag| flag == "Bash(echo)"), "{asked:?}");
        let shell = asked.windows(2).find(|pair| pair[0] == "--disallowed-tools").map(|pair| pair[1].as_str()).unwrap_or("");
        assert!(shell.split(',').any(|name| name == "run_terminal_command"), "{asked:?}");
        assert_eq!(silent_facts().echo_asks, Some(false), "echo itself was seen to finish without asking");
        let allowed = hold_arguments(|_| Decision::Allow);
        assert!(allowed.is_empty(), "{allowed:?}");
    }
}
