//! Account profiles. These are not gate profiles.
//!
//! A gate profile (`reviewer`, `builder`, `research`, `custom`) still decides how a session is checked.
//! An account profile is a person-shaped split on this machine: its own CLI login folders and its own
//! keychain entries. The original profile, `machine`, keeps the logins and keychain entries that already
//! exist. Every profile created after that starts empty.

mod vaults;

use std::ffi::OsString;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::connections::KeychainProvider;

pub use vaults::{BitwardenProvider, OnePasswordProvider};

/// The profile that keeps this computer's existing CLI logins and unprefixed keychain entries.
pub const MACHINE_ID: &str = "machine";
const MACHINE_NAME: &str = "This computer";

static STATE: OnceLock<Arc<ProfileState>> = OnceLock::new();

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Account {
    id: String,
    name: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct FileBody {
    active: String,
    profiles: Vec<Account>,
}

pub struct ProfileState {
    path: PathBuf,
    root: PathBuf,
    body: Mutex<FileBody>,
    keychain: Arc<KeychainProvider>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ProfileView {
    pub id: String,
    pub name: String,
    /// False only for [`MACHINE_ID`], which uses the CLI homes already on this computer.
    pub isolated: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ProfileList {
    pub active: String,
    pub profiles: Vec<ProfileView>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ToolStatus {
    pub signed_in: bool,
    pub account: Option<String>,
}

impl ProfileState {
    pub fn open(app_data: &Path, keychain: Arc<KeychainProvider>) -> Result<Arc<Self>, String> {
        let root = app_data.join("profiles");
        fs::create_dir_all(&root).map_err(|e| format!("the profiles folder could not be made: {e}"))?;
        let path = root.join("accounts.json");
        let body = if path.is_file() {
            let text = fs::read_to_string(&path).map_err(|e| format!("account profiles could not be read: {e}"))?;
            serde_json::from_str(&text).map_err(|_| "account profiles could not be read".to_string())?
        } else {
            FileBody { active: MACHINE_ID.to_string(), profiles: vec![Account { id: MACHINE_ID.to_string(), name: MACHINE_NAME.to_string() }] }
        };
        let state = Arc::new(Self { path, root, body: Mutex::new(body), keychain });
        state.validate()?;
        state.save()?;
        state.apply_scope();
        Ok(state)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, FileBody> {
        self.body.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn validate(&self) -> Result<(), String> {
        let body = self.lock();
        if !body.profiles.iter().any(|profile| profile.id == MACHINE_ID) {
            return Err("the original account profile is missing".to_string());
        }
        if !body.profiles.iter().any(|profile| profile.id == body.active) {
            return Err("the selected account profile is not in the list".to_string());
        }
        Ok(())
    }

    fn save(&self) -> Result<(), String> {
        let text = serde_json::to_string_pretty(&*self.lock()).map_err(|_| "account profiles could not be saved".to_string())?;
        let tmp = self.path.with_extension("tmp");
        fs::write(&tmp, text).map_err(|e| format!("account profiles could not be saved: {e}"))?;
        match fs::rename(&tmp, &self.path) {
            Ok(()) => Ok(()),
            Err(_) => {
                let _ = fs::remove_file(&self.path);
                fs::rename(&tmp, &self.path).map_err(|e| format!("account profiles could not be saved: {e}"))
            }
        }
    }

    pub fn list(&self) -> ProfileList {
        let body = self.lock();
        ProfileList {
            active: body.active.clone(),
            profiles: body.profiles.iter().map(|profile| ProfileView { id: profile.id.clone(), name: profile.name.clone(), isolated: profile.id != MACHINE_ID }).collect(),
        }
    }

    pub fn active_id(&self) -> String {
        self.lock().active.clone()
    }

    pub fn create(&self, name: &str) -> Result<ProfileView, String> {
        let name = clean_name(name)?;
        let mut body = self.lock();
        if body.profiles.iter().any(|profile| profile.name.eq_ignore_ascii_case(&name)) {
            return Err(format!("an account profile named {name:?} already exists"));
        }
        let id = new_id()?;
        body.profiles.push(Account { id: id.clone(), name: name.clone() });
        drop(body);
        self.save()?;
        Ok(ProfileView { id, name, isolated: true })
    }

    pub fn select(&self, id: &str) -> Result<(), String> {
        {
            let mut body = self.lock();
            if !body.profiles.iter().any(|profile| profile.id == id) {
                return Err("that account profile is not in the list".to_string());
            }
            body.active = id.to_string();
        }
        self.save()?;
        self.apply_scope();
        Ok(())
    }

    fn apply_scope(&self) {
        let id = self.active_id();
        self.keychain.set_scope(if id == MACHINE_ID { "" } else { &id });
    }

    fn profile_dir(&self) -> PathBuf {
        self.root.join(self.active_id())
    }

    fn isolated(&self) -> bool {
        self.active_id() != MACHINE_ID
    }

    /// Points one backend's process at this profile's login folder. The original profile is left alone.
    pub fn overlay(&self, backend: &str, kept: &mut Vec<(OsString, OsString)>) {
        if !self.isolated() {
            return;
        }
        strip_tokens(kept);
        let (key, folder) = match backend {
            "grok" => ("GROK_HOME", "grok"),
            "codex" => ("CODEX_HOME", "codex"),
            "claude" => ("CLAUDE_CONFIG_DIR", "claude"),
            _ => return,
        };
        let dir = self.profile_dir().join(folder);
        let _ = fs::create_dir_all(&dir);
        set_env(kept, key, dir);
    }
}

/// Installs the process-wide profile state. A second call is ignored.
pub fn install(app_data: &Path, keychain: Arc<KeychainProvider>) -> Result<(), String> {
    let state = ProfileState::open(app_data, keychain)?;
    let _ = STATE.set(state);
    Ok(())
}

pub fn active_id() -> String {
    STATE.get().map(|state| state.active_id()).unwrap_or_else(|| MACHINE_ID.to_string())
}

/// Points one backend's process at the active profile's login folder. The original profile is left alone.
/// Inherited vendor tokens are removed for every other profile so a work login cannot see a personal key.
pub fn overlay_backend(backend: &str, kept: &mut Vec<(OsString, OsString)>) {
    let Some(state) = STATE.get() else { return };
    state.overlay(backend, kept);
}

pub fn list() -> Result<ProfileList, String> {
    Ok(state()?.list())
}

pub fn create(name: &str) -> Result<ProfileView, String> {
    state()?.create(name)
}

pub fn select(id: &str) -> Result<(), String> {
    state()?.select(id)
}

pub fn github_status() -> Result<ToolStatus, String> {
    let program = find_program("gh").ok_or_else(|| "GitHub CLI (gh) is not installed".to_string())?;
    let (_code, text) = run_capture(&program, &["auth", "status"], github_env()?)?;
    Ok(parse_github_status(&text))
}

/// Opens a console for an interactive sign-in. The token stays in that tool's own files, not in this app.
pub fn sign_in(tool: &str) -> Result<(), String> {
    let state = state()?;
    let isolated = state.isolated();
    let dir = state.profile_dir();
    let (program, args, home_key, home_folder) = match tool {
        "grok" => (crate::supervisor::grok::launch::default_program(), vec!["login"], Some("GROK_HOME"), Some("grok")),
        "codex" => (find_program("codex").ok_or_else(|| "Codex CLI is not installed".to_string())?, vec!["login"], Some("CODEX_HOME"), Some("codex")),
        "claude" => (find_program("claude").ok_or_else(|| "Claude CLI is not installed".to_string())?, vec!["auth", "login"], Some("CLAUDE_CONFIG_DIR"), Some("claude")),
        "github" => (find_program("gh").ok_or_else(|| "GitHub CLI (gh) is not installed".to_string())?, vec!["auth", "login"], Some("GH_CONFIG_DIR"), Some("gh")),
        "1password" => (find_program("op").ok_or_else(|| "1Password CLI (op) is not installed".to_string())?, vec!["signin"], Some("OP_CONFIG_DIR"), Some("op")),
        _ => return Err("sign-in is offered for grok, codex, claude, github, and 1password".to_string()),
    };
    if !program.exists() && program.components().count() > 1 {
        return Err(format!("{} is not installed", program.display()));
    }
    let home = match (isolated, home_key, home_folder) {
        (true, Some(key), Some(folder)) => {
            let home = dir.join(folder);
            fs::create_dir_all(&home).map_err(|e| format!("the sign-in folder could not be made: {e}"))?;
            Some((key, home))
        }
        _ => None,
    };
    // A 1Password console is a person signing in. The service-account token stays in the keychain and is not given to this window.
    let strip = isolated || tool == "1password";
    open_console(&program, &args, home.as_ref().map(|(key, path)| (*key, path.as_path())), strip)
}

fn state() -> Result<Arc<ProfileState>, String> {
    STATE.get().cloned().ok_or_else(|| "account profiles are not available".to_string())
}

/// Opens a console for an interactive login. A windowed app has no console of its own, so on Windows this asks `start` for one.
fn open_console(program: &Path, args: &[&str], home: Option<(&str, &Path)>, isolated: bool) -> Result<(), String> {
    let mut command = Command::new(if cfg!(windows) { "cmd.exe" } else { program.as_os_str().to_str().unwrap_or("sh") });
    if cfg!(windows) {
        command.arg("/d").arg("/c").arg("start").arg("Dream Command sign-in").arg("cmd").arg("/k").arg(program);
        command.args(args);
    } else {
        command = Command::new(program);
        command.args(args);
    }
    if let Some((key, path)) = home {
        command.env(key, path);
    }
    if isolated {
        for name in TOKEN_NAMES {
            command.env_remove(name);
        }
    }
    command.spawn().map_err(|e| format!("the sign-in window could not be opened: {e}"))?;
    Ok(())
}

fn clean_name(name: &str) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > 40 || name.chars().any(|c| c.is_control()) {
        return Err("a profile name is 1 to 40 characters".to_string());
    }
    Ok(name.to_string())
}

fn new_id() -> Result<String, String> {
    let mut bytes = [0u8; 4];
    getrandom::fill(&mut bytes).map_err(|_| "a profile id could not be chosen".to_string())?;
    Ok(format!("p{}", bytes.iter().map(|byte| format!("{byte:02x}")).collect::<String>()))
}

const TOKEN_NAMES: &[&str] = &[
    "XAI_API_KEY",
    "ANTHROPIC_API_KEY",
    "CLAUDE_CODE_OAUTH_TOKEN",
    "OPENAI_API_KEY",
    "GH_TOKEN",
    "GITHUB_TOKEN",
    "GH_ENTERPRISE_TOKEN",
    "BWS_ACCESS_TOKEN",
    "OP_SERVICE_ACCOUNT_TOKEN",
    "OP_CONNECT_TOKEN",
    "OP_SESSION",
    "BW_SESSION",
];

fn strip_tokens(kept: &mut Vec<(OsString, OsString)>) {
    kept.retain(|(name, _)| !TOKEN_NAMES.iter().any(|token| name.to_string_lossy().eq_ignore_ascii_case(token)));
}

fn set_env(kept: &mut Vec<(OsString, OsString)>, key: &str, value: PathBuf) {
    kept.retain(|(name, _)| !name.to_string_lossy().eq_ignore_ascii_case(key));
    kept.push((OsString::from(key), value.into_os_string()));
}

fn github_env() -> Result<Vec<(OsString, OsString)>, String> {
    let state = state()?;
    if !state.isolated() {
        return Ok(Vec::new());
    }
    let dir = state.profile_dir().join("gh");
    fs::create_dir_all(&dir).map_err(|e| format!("the GitHub config folder could not be made: {e}"))?;
    Ok(vec![(OsString::from("GH_CONFIG_DIR"), dir.into_os_string())])
}

fn strip_ansi(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\u{1b}' && chars.peek() == Some(&'[') {
            chars.next();
            for next in chars.by_ref() {
                if next.is_ascii_alphabetic() {
                    break;
                }
            }
            continue;
        }
        out.push(ch);
    }
    out
}

/// The account on a line that says the user is logged in. A later "not logged" line does not erase it.
fn account_on_logged_in_line(line: &str) -> Option<String> {
    let lower = line.to_ascii_lowercase();
    if lower.contains("not logged") || !lower.contains("logged in") {
        return None;
    }
    let at = lower.find("account")?;
    let rest = line.get(at + "account".len()..).or_else(|| lower.get(at + "account".len()..))?;
    let name: String = rest.chars().skip_while(|c| !c.is_ascii_alphanumeric()).take_while(|c| c.is_ascii_alphanumeric() || *c == '-').collect();
    if name.is_empty() { None } else { Some(name) }
}

pub fn parse_github_status(text: &str) -> ToolStatus {
    let mut signed_in = false;
    let mut account = None;
    for line in strip_ansi(text).lines() {
        let lower = line.to_ascii_lowercase();
        if lower.contains("logged in") && !lower.contains("not logged") {
            signed_in = true;
        }
        if account.is_none() {
            account = account_on_logged_in_line(line);
        }
    }
    ToolStatus { signed_in, account }
}

fn find_program(name: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        for suffix in ["", ".exe", ".cmd"] {
            let candidate = dir.join(format!("{name}{suffix}"));
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

fn run_capture(program: &Path, args: &[&str], extra: Vec<(OsString, OsString)>) -> Result<(i32, String), String> {
    let mut command = Command::new(program);
    command.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    for (key, value) in &extra {
        command.env(key, value);
    }
    if !extra.is_empty() {
        for name in TOKEN_NAMES {
            command.env_remove(name);
        }
    }
    let mut child = command.spawn().map_err(|e| format!("{} could not be started: {e}", program.display()))?;
    let started = Instant::now();
    let limit = Duration::from_secs(20);
    loop {
        if let Some(status) = child.try_wait().map_err(|e| format!("{} could not be read: {e}", program.display()))? {
            let mut bytes = Vec::new();
            if let Some(mut stdout) = child.stdout.take() {
                let _ = stdout.read_to_end(&mut bytes);
            }
            if let Some(mut stderr) = child.stderr.take() {
                let _ = stderr.read_to_end(&mut bytes);
            }
            return Ok((status.code().unwrap_or(1), String::from_utf8_lossy(&bytes).into_owned()));
        }
        if started.elapsed() > limit {
            let _ = child.kill();
            return Err(format!("{} did not finish", program.display()));
        }
        std::thread::sleep(Duration::from_millis(30));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_profile_is_isolated_and_the_original_profile_is_not() {
        let dir = std::env::temp_dir().join(format!("dream-cmd-profiles-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let keychain = Arc::new(KeychainProvider::without_store());
        let state = ProfileState::open(&dir, keychain).unwrap();
        let listed = state.list();
        assert_eq!(listed.active, MACHINE_ID);
        assert_eq!(listed.profiles[0].isolated, false);
        let created = state.create("Work").unwrap();
        assert!(created.isolated);
        state.select(&created.id).unwrap();
        assert_eq!(state.active_id(), created.id);
        assert!(state.create("work").is_err());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn github_status_reads_the_account_and_rejects_the_signed_out_line() {
        let signed_in = parse_github_status("github.com\n  ✓ Logged in to github.com account octocat (keyring)\n");
        assert_eq!(signed_in, ToolStatus { signed_in: true, account: Some("octocat".to_string()) });
        let marked = parse_github_status("\u{1b}[32m\u{2713}\u{1b}[0m Logged in to github.com account \u{1b}[1mSeayInsights\u{1b}[0m (keyring)\n  - Active account: true\n  - Token: github_pat_secret\n");
        assert_eq!(marked.account.as_deref(), Some("SeayInsights"));
        let spaced = parse_github_status("Logged in to github.com\n  \u{2713} Logged in to github.com account\u{a0}SeayInsights (keyring)\nYou are not logged into any GitHub hosts\n");
        assert_eq!(spaced, ToolStatus { signed_in: true, account: Some("SeayInsights".to_string()) });
        let signed_out = parse_github_status("You are not logged into any GitHub hosts");
        assert_eq!(signed_out.signed_in, false);
    }

    #[test]
    fn an_isolated_backend_overlay_replaces_the_login_folder_and_drops_a_token() {
        let dir = std::env::temp_dir().join(format!("dream-cmd-profiles-overlay-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let keychain = Arc::new(KeychainProvider::without_store());
        let state = ProfileState::open(&dir, keychain).unwrap();
        let mut kept = vec![(OsString::from("CODEX_HOME"), OsString::from("C:\\machine")), (OsString::from("OPENAI_API_KEY"), OsString::from("secret"))];
        state.overlay("codex", &mut kept);
        assert!(kept.iter().any(|(name, _)| name.to_string_lossy() == "OPENAI_API_KEY"));
        let created = state.create("Personal").unwrap();
        state.select(&created.id).unwrap();
        state.overlay("codex", &mut kept);
        assert!(kept.iter().all(|(name, _)| name.to_string_lossy() != "OPENAI_API_KEY"));
        let home = kept.iter().find(|(name, _)| name.to_string_lossy() == "CODEX_HOME").unwrap().1.clone();
        assert!(PathBuf::from(home).ends_with("codex"));
        let _ = fs::remove_dir_all(&dir);
    }
}
