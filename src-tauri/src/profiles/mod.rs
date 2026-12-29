//! Account profiles. These are not gate profiles.
//!
//! A gate profile (`reviewer`, `builder`, `research`, `custom`) still decides how a session is checked.
//! An account profile is a person-shaped split on this machine: its own CLI login folders and its own
//! keychain entries. The original profile, `machine`, keeps the logins and keychain entries that already
//! exist. Antigravity is the exception: every profile, including `machine`, uses its own folder under the
//! profiles directory. Every profile created after `machine` starts empty.

mod vaults;

use std::collections::HashMap;
use std::ffi::OsString;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use crate::process_tree::ProcessTree;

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

/// What the window shows for one CLI. `message` is the CLI's own text, with tokens removed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SignInReport {
    pub installed: bool,
    pub signed_in: bool,
    pub account: Option<String>,
    pub message: String,
    pub pending: bool,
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

    /// The Antigravity login for the selected profile. It lives under this app's profiles folder, including for
    /// "This computer", so `agy` does not read or write the Gemini login already on this computer.
    pub fn antigravity_login(&self) -> Result<AntigravityLogin, String> {
        let root = self.profile_dir().join("antigravity");
        let login = AntigravityLogin { gemini_dir: root.join("gemini"), app_data_dir: root.join("app-data") };
        fs::create_dir_all(&login.gemini_dir).map_err(|e| format!("the Antigravity login folder could not be made: {e}"))?;
        fs::create_dir_all(&login.app_data_dir).map_err(|e| format!("the Antigravity login folder could not be made: {e}"))?;
        Ok(login)
    }

    /// Points one backend's process at this profile's login folder. The original profile is left alone, except
    /// Antigravity, which always uses the folder from [`Self::antigravity_login`].
    pub fn overlay(&self, backend: &str, kept: &mut Vec<(OsString, OsString)>) {
        if backend == "antigravity" {
            set_env_text(kept, "AGY_CLI_FORCE_FILE_TOKEN_STORAGE", "1");
            return;
        }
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

/// Where the selected profile keeps its Antigravity login. `None` when account profiles are not installed (tests that
/// start `agy` directly).
pub fn antigravity_login() -> Option<AntigravityLogin> {
    STATE.get().and_then(|state| state.antigravity_login().ok())
}

/// The two directories `agy acp` is given so its login stays in the selected profile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AntigravityLogin {
    pub gemini_dir: PathBuf,
    pub app_data_dir: PathBuf,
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

#[derive(Debug)]
struct SignInPlan {
    program: PathBuf,
    args: Vec<String>,
    /// Set only when this profile keeps its own login folder.
    home: Option<(&'static str, PathBuf)>,
    /// Antigravity forces file storage so the shared keyring entry is not used.
    extra: Vec<(&'static str, String)>,
    strip_tokens: bool,
}

fn sign_in_plan(state: &ProfileState, tool: &str) -> Result<SignInPlan, String> {
    let isolated = state.isolated();
    let (program, args, home_key, home_folder, extra) = match tool {
        "grok" => (crate::supervisor::grok::launch::default_program(), vec!["login".to_string()], Some("GROK_HOME"), Some("grok"), Vec::new()),
        "codex" => (crate::supervisor::codex::launch::default_program(), vec!["login".to_string()], Some("CODEX_HOME"), Some("codex"), Vec::new()),
        "claude" => (find_program("claude").ok_or_else(|| "Claude CLI is not installed".to_string())?, vec!["auth".to_string(), "login".to_string()], Some("CLAUDE_CONFIG_DIR"), Some("claude"), Vec::new()),
        "github" => (find_program("gh").ok_or_else(|| "GitHub CLI (gh) is not installed".to_string())?, vec!["auth".to_string(), "login".to_string()], Some("GH_CONFIG_DIR"), Some("gh"), Vec::new()),
        "1password" => (find_program("op").ok_or_else(|| "1Password CLI (op) is not installed".to_string())?, vec!["signin".to_string()], Some("OP_CONFIG_DIR"), Some("op"), Vec::new()),
        "antigravity" => {
            let program = crate::supervisor::antigravity::launch::default_program();
            if !program.is_file() {
                return Err("Antigravity CLI (agy) is not installed".to_string());
            }
            let login = state.antigravity_login()?;
            (
                program,
                vec!["acp".to_string(), "--login".to_string(), "--gemini-dir".to_string(), login.gemini_dir.display().to_string(), "--app-data-dir".to_string(), login.app_data_dir.display().to_string()],
                None,
                None,
                vec![("AGY_CLI_FORCE_FILE_TOKEN_STORAGE", "1".to_string())],
            )
        }
        _ => return Err("sign-in is offered for grok, codex, claude, github, 1password, and antigravity".to_string()),
    };
    if !program.is_file() && program.components().count() > 1 {
        return Err(format!("{} is not installed", program.display()));
    }
    let home = match (isolated, home_key, home_folder) {
        (true, Some(key), Some(folder)) => {
            let home = state.profile_dir().join(folder);
            fs::create_dir_all(&home).map_err(|e| format!("the sign-in folder could not be made: {e}"))?;
            Some((key, home))
        }
        _ => None,
    };
    // A 1Password or Antigravity console must not receive a token from the environment.
    let strip_tokens = isolated || tool == "1password" || tool == "antigravity";
    Ok(SignInPlan { program, args, home, extra, strip_tokens })
}

/// Starts sign-in without a console window. A CLI that is already signed in is not started again.
/// The first lines it prints (a URL, a code, an error) are in the report. Later lines are `sign_in_read`.
pub fn sign_in(tool: &str) -> Result<SignInReport, String> {
    if sign_in_running(tool)? {
        return sign_in_read(tool);
    }
    live_sign_ins().lock().unwrap_or_else(|e| e.into_inner()).remove(tool);
    let mut status = tool_status(tool)?;
    if !status.installed || status.signed_in {
        if status.signed_in {
            status.message = match &status.account {
                Some(account) => format!("Already signed in as {account}."),
                None => "Already signed in.".to_string(),
            };
        }
        return Ok(status);
    }
    let state = state()?;
    let plan = sign_in_plan(&state, tool)?;
    start_hidden(&plan, tool)?;
    thread::sleep(Duration::from_millis(400));
    sign_in_read(tool)
}

/// The latest text from a sign-in that is still running, or the status once it has exited.
pub fn sign_in_read(tool: &str) -> Result<SignInReport, String> {
    let finished = {
        let live = live_sign_ins().lock().unwrap_or_else(|e| e.into_inner());
        let Some(entry) = live.get(tool) else {
            return tool_status(tool);
        };
        let mut child = entry.child.lock().unwrap_or_else(|e| e.into_inner());
        match child.try_wait().map_err(|e| format!("sign-in could not be read: {e}"))? {
            None => {
                let text = public_text(&entry.text.lock().unwrap_or_else(|e| e.into_inner()));
                return Ok(SignInReport {
                    installed: true,
                    signed_in: false,
                    account: None,
                    message: if text.is_empty() { "Sign-in is running. Anything it prints shows here.".to_string() } else { text },
                    pending: true,
                });
            }
            Some(status) => Some((status.code().unwrap_or(1), entry.text.lock().unwrap_or_else(|e| e.into_inner()).clone())),
        }
    };
    if let Some((code, text)) = finished {
        live_sign_ins().lock().unwrap_or_else(|e| e.into_inner()).remove(tool);
        let mut status = tool_status(tool)?;
        let shown = public_text(&text);
        if !shown.is_empty() {
            status.message = if status.signed_in { format!("{shown}\n{}", status.message) } else { shown };
        } else if !status.signed_in {
            status.message = format!("Sign-in ended ({code}).");
        }
        status.pending = false;
        return Ok(status);
    }
    tool_status(tool)
}

/// Whether this profile's CLI is installed and signed in. Nothing is started for login, and no token is returned.
pub fn tool_status(tool: &str) -> Result<SignInReport, String> {
    match tool {
        "grok" => grok_status(),
        "codex" => exit_status("codex", "Codex"),
        "claude" => claude_status(),
        "github" => github_report(),
        "1password" => op_status(),
        "antigravity" => antigravity_status(),
        _ => Err("sign-in is offered for grok, codex, claude, github, 1password, and antigravity".to_string()),
    }
}

fn state() -> Result<Arc<ProfileState>, String> {
    STATE.get().cloned().ok_or_else(|| "account profiles are not available".to_string())
}

struct LiveSignIn {
    child: Mutex<Child>,
    /// Kept so the process and anything it starts end when this entry is dropped.
    _tree: ProcessTree,
    text: Arc<Mutex<String>>,
    /// Open only for a CLI that asks for something it cannot get from a browser (Antigravity asks for the code the
    /// browser shows). Every other sign-in gets no input, as before.
    input: Arc<Mutex<Option<ChildStdin>>>,
}

fn live_sign_ins() -> &'static Mutex<HashMap<String, LiveSignIn>> {
    static LIVE: OnceLock<Mutex<HashMap<String, LiveSignIn>>> = OnceLock::new();
    LIVE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn sign_in_running(tool: &str) -> Result<bool, String> {
    let live = live_sign_ins().lock().unwrap_or_else(|e| e.into_inner());
    let Some(entry) = live.get(tool) else { return Ok(false) };
    let mut child = entry.child.lock().unwrap_or_else(|e| e.into_inner());
    Ok(child.try_wait().map_err(|e| format!("sign-in could not be read: {e}"))?.is_none())
}

fn start_hidden(plan: &SignInPlan, tool: &str) -> Result<(), String> {
    let mut command = Command::new(&plan.program);
    let asks_for_a_code = takes_a_pasted_code(tool);
    command.args(&plan.args).stdin(if asks_for_a_code { Stdio::piped() } else { Stdio::null() }).stdout(Stdio::piped()).stderr(Stdio::piped());
    if let Some((key, path)) = &plan.home {
        command.env(key, path);
    }
    for (key, value) in &plan.extra {
        command.env(key, value);
    }
    if plan.strip_tokens {
        for name in TOKEN_NAMES {
            command.env_remove(name);
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    ProcessTree::prepare(&mut command);
    let mut child = command.spawn().map_err(|e| format!("sign-in could not be started: {e}"))?;
    let tree = ProcessTree::adopt(&child);
    let text = Arc::new(Mutex::new(String::new()));
    let input = child.stdin.take();
    if let Some(stdout) = child.stdout.take() {
        pump(stdout, Arc::clone(&text));
    }
    if let Some(stderr) = child.stderr.take() {
        pump(stderr, Arc::clone(&text));
    }
    live_sign_ins().lock().unwrap_or_else(|e| e.into_inner()).insert(tool.to_string(), LiveSignIn { child: Mutex::new(child), _tree: tree, text, input: Arc::new(Mutex::new(input)) });
    Ok(())
}

/// Antigravity's login prints a link, then waits for the code the browser shows (or the address of the page it ends on)
/// to be typed back. With no input it read the end of the input and said "login cancelled", so it could never finish.
fn takes_a_pasted_code(tool: &str) -> bool {
    tool == "antigravity"
}

/// The first `https` address in the CLI's text, without the punctuation around it. Any other kind of address is ignored:
/// the app opens only a web page the CLI asked the person to visit.
pub fn first_https_url(text: &str) -> Option<String> {
    text.split_whitespace().find_map(|word| {
        let at = word.find("https://")?;
        let candidate = word[at..].trim_end_matches(|c: char| matches!(c, '.' | ',' | ';' | ')' | ']' | '>' | '"' | '\''));
        let parsed = url::Url::parse(candidate).ok()?;
        (parsed.scheme() == "https" && parsed.host_str().is_some_and(|host| !host.is_empty()) && candidate.len() <= 4_000).then(|| candidate.to_string())
    })
}

/// One line of at most 4,000 characters: what the person pasted, with the spaces around it removed.
pub fn clean_sign_in_code(code: &str) -> Result<String, String> {
    let code = code.trim();
    if code.is_empty() {
        return Err("paste the code the browser showed".to_string());
    }
    if code.chars().count() > 4_000 || code.chars().any(|c| c.is_control()) {
        return Err("that is not a code: it must be one line of text".to_string());
    }
    Ok(code.to_string())
}

/// A glog line (`I1229 11:40:24.735214 1 browser.go:58] ...`) is the CLI's log for its author, not something to read or open.
fn is_log_line(line: &str) -> bool {
    let b = line.trim_start().as_bytes();
    b.len() > 22 && matches!(b[0], b'I' | b'W' | b'E' | b'F') && b[1..5].iter().all(u8::is_ascii_digit) && b[5] == b' ' && b[8] == b':' && b[11] == b':' && b[14] == b'.'
}

fn without_log_lines(text: &str) -> String {
    text.lines().filter(|line| !is_log_line(line)).collect::<Vec<_>>().join("\n")
}

/// The link the running sign-in printed, opened in the default browser.
pub fn open_sign_in_link(tool: &str) -> Result<(), String> {
    let link = {
        let live = live_sign_ins().lock().unwrap_or_else(|e| e.into_inner());
        let entry = live.get(tool).filter(|entry| entry.child.lock().unwrap_or_else(|e| e.into_inner()).try_wait().map(|done| done.is_none()).unwrap_or(false));
        let Some(entry) = entry else { return Err("a sign-in is not running".to_string()) };
        // the same lines the person is shown: a link in the CLI's own log is not the sign-in link
        let shown = without_log_lines(&public_text(&entry.text.lock().unwrap_or_else(|e| e.into_inner())));
        first_https_url(&shown)
    };
    let link = link.ok_or_else(|| "the sign-in has not printed a link yet".to_string())?;
    open_in_browser(&link)
}

fn open_in_browser(url: &str) -> Result<(), String> {
    #[cfg(windows)]
    let mut command = {
        use std::os::windows::process::CommandExt;
        let mut command = Command::new("rundll32");
        command.args(["url.dll,FileProtocolHandler", url]).creation_flags(0x0800_0000);
        command
    };
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut command = Command::new("open");
        command.arg(url);
        command
    };
    #[cfg(all(unix, not(target_os = "macos")))]
    let mut command = {
        let mut command = Command::new("xdg-open");
        command.arg(url);
        command
    };
    let mut child = command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|e| format!("the browser could not be opened: {e}"))?;
    thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// Gives the running sign-in the code the person pasted, as one line. The code is not kept or shown.
pub fn submit_sign_in_code(tool: &str, code: &str) -> Result<SignInReport, String> {
    if !takes_a_pasted_code(tool) {
        return Err("this sign-in does not ask for a code".to_string());
    }
    let code = clean_sign_in_code(code)?;
    // The pipe is taken out of the map's lock before it is written: a CLI that is not reading would otherwise hold every
    // sign-in still. A second code while the first is still being taken is refused, not queued.
    let input = {
        let live = live_sign_ins().lock().unwrap_or_else(|e| e.into_inner());
        let entry = live.get(tool).filter(|entry| entry.child.lock().unwrap_or_else(|e| e.into_inner()).try_wait().map(|done| done.is_none()).unwrap_or(false));
        let Some(entry) = entry else { return Err("a sign-in is not running".to_string()) };
        Arc::clone(&entry.input)
    };
    {
        let mut held = input.try_lock().map_err(|_| "the sign-in is still taking the last code".to_string())?;
        let Some(pipe) = held.as_mut() else { return Err("a sign-in is not running".to_string()) };
        pipe.write_all(code.as_bytes()).and_then(|()| pipe.write_all(b"\n")).and_then(|()| pipe.flush()).map_err(|e| format!("the code could not be sent: {e}"))?;
    }
    sign_in_read(tool)
}

fn pump(mut reader: impl Read + Send + 'static, text: Arc<Mutex<String>>) {
    thread::spawn(move || {
        let mut buf = [0u8; 1024];
        loop {
            match reader.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    let mut held = text.lock().unwrap_or_else(|e| e.into_inner());
                    if held.len() < 16_000 {
                        held.push_str(&String::from_utf8_lossy(&buf[..n]));
                    }
                }
            }
        }
    });
}

fn report(installed: bool, signed_in: bool, account: Option<String>, message: impl Into<String>) -> SignInReport {
    SignInReport { installed, signed_in, account, message: message.into(), pending: false }
}

fn missing(label: &str) -> SignInReport {
    report(false, false, None, format!("{label} is not installed."))
}

fn grok_status() -> Result<SignInReport, String> {
    let program = crate::supervisor::grok::launch::default_program();
    if !program.is_file() {
        return Ok(missing("Grok"));
    }
    let mut environment = crate::supervisor::grok::launch::environment(std::env::vars_os());
    if let Ok(state) = state() {
        state.overlay("grok", &mut environment.kept);
    }
    match crate::supervisor::grok::launch::capture(&program, &["models"], &environment.kept, Duration::from_secs(8)) {
        Ok((code, text)) => {
            let signed = crate::supervisor::grok::launch::signed_in_text(&text, code);
            Ok(report(true, signed, None, if signed { "Signed in." } else { "Not signed in." }))
        }
        Err(_) => Ok(report(true, false, None, "Not signed in.")),
    }
}

fn exit_status(tool: &str, label: &str) -> Result<SignInReport, String> {
    let state = state()?;
    let plan = match sign_in_plan(&state, tool) {
        Ok(plan) => plan,
        Err(_) => return Ok(missing(label)),
    };
    if !plan.program.is_file() {
        return Ok(missing(label));
    }
    let args: Vec<&str> = match tool {
        "codex" => vec!["login", "status"],
        _ => return Err(format!("{label} has no status check")),
    };
    match capture_with_plan(&plan, &args) {
        Ok((0, _)) => Ok(report(true, true, None, "Signed in.")),
        Ok(_) => Ok(report(true, false, None, "Not signed in.")),
        Err(_) => Ok(report(true, false, None, "Not signed in.")),
    }
}

fn claude_status() -> Result<SignInReport, String> {
    let state = state()?;
    let plan = match sign_in_plan(&state, "claude") {
        Ok(plan) => plan,
        Err(_) => return Ok(missing("Claude")),
    };
    if !plan.program.is_file() {
        return Ok(missing("Claude"));
    }
    match capture_with_plan(&plan, &["auth", "status", "--json"]) {
        Ok((code, text)) => {
            let signed = code == 0 && (text.contains("\"loggedIn\":true") || text.contains("\"loggedIn\": true"));
            let account = json_string_field(&text, "email").filter(|value| value.contains('@'));
            let message = if signed {
                match &account {
                    Some(email) => format!("Signed in as {email}."),
                    None => "Signed in.".to_string(),
                }
            } else {
                "Not signed in.".to_string()
            };
            Ok(report(true, signed, account, message))
        }
        Err(_) => Ok(report(true, false, None, "Not signed in.")),
    }
}

fn github_report() -> Result<SignInReport, String> {
    match github_status() {
        Ok(status) => {
            let message = if status.signed_in {
                match &status.account {
                    Some(account) => format!("Signed in as {account}."),
                    None => "Signed in.".to_string(),
                }
            } else {
                "Not signed in.".to_string()
            };
            Ok(report(true, status.signed_in, status.account, message))
        }
        Err(message) if message.contains("not installed") => Ok(missing("GitHub CLI")),
        Err(_) => Ok(report(true, false, None, "Not signed in.")),
    }
}

fn op_status() -> Result<SignInReport, String> {
    let Some(program) = find_program("op") else { return Ok(missing("1Password CLI")) };
    match run_capture(&program, &["whoami"], Vec::new()) {
        Ok((0, text)) => {
            let account = public_text(&text).split_whitespace().find(|word| word.contains('@') && !word.contains("://")).map(|word| word.trim_matches(|c: char| c == ',' || c == '.').to_string());
            let message = match &account {
                Some(email) => format!("Signed in as {email}."),
                None => "Signed in.".to_string(),
            };
            Ok(report(true, true, account, message))
        }
        _ => Ok(report(true, false, None, "Not signed in.")),
    }
}

fn antigravity_status() -> Result<SignInReport, String> {
    let program = crate::supervisor::antigravity::launch::default_program();
    if !program.is_file() {
        return Ok(missing("Antigravity"));
    }
    let login = state()?.antigravity_login()?;
    let names = ["oauth_creds.json", "credentials.json", "google_accounts.json"];
    let signed = names.iter().any(|name| file_has_bytes(&login.gemini_dir.join(name)) || file_has_bytes(&login.app_data_dir.join(name)));
    Ok(report(true, signed, None, if signed { "Signed in for this profile." } else { "Not signed in." }))
}

fn file_has_bytes(path: &Path) -> bool {
    fs::metadata(path).map(|meta| meta.is_file() && meta.len() > 0).unwrap_or(false)
}

fn capture_with_plan(plan: &SignInPlan, args: &[&str]) -> Result<(i32, String), String> {
    let mut extra = Vec::new();
    if let Some((key, path)) = &plan.home {
        extra.push((OsString::from(*key), path.clone().into_os_string()));
    }
    for (key, value) in &plan.extra {
        extra.push((OsString::from(*key), OsString::from(value)));
    }
    run_capture(&plan.program, args, extra)
}

fn json_string_field(text: &str, field: &str) -> Option<String> {
    let key = format!("\"{field}\"");
    let at = text.find(&key)?;
    let rest = text[at + key.len()..].trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = rest.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            if let Some(next) = chars.next() { out.push(next); }
            continue;
        }
        if ch == '"' { break; }
        out.push(ch);
        if out.len() > 80 { return None; }
    }
    if out.is_empty() { None } else { Some(out) }
}

/// The CLI's text with ANSI and token-shaped words removed. A URL is kept.
pub fn public_text(raw: &str) -> String {
    let mut out = String::new();
    for line in strip_ansi(raw).lines() {
        let shown = line.split_whitespace().map(redact_word).collect::<Vec<_>>().join(" ");
        if shown.is_empty() { continue; }
        if !out.is_empty() { out.push('\n'); }
        out.push_str(&shown);
        if out.chars().count() > 4_000 { break; }
    }
    if out.chars().count() > 4_000 {
        out = out.chars().take(4_000).collect();
        out.push('…');
    }
    out
}

fn redact_word(word: &str) -> String {
    let lower = word.to_ascii_lowercase();
    const PREFIXES: &[&str] = &["ghp_", "github_pat_", "sk-", "ops_", "op_session"];
    // A link keeps its random parts (`sk-` or `ops_` can turn up in a code challenge and hid the whole link): only the
    // prefixes that name a token on their own count inside one.
    const IN_A_LINK: &[&str] = &["ghp_", "github_pat_"];
    let prefixes = if lower.contains("https://") { IN_A_LINK } else { PREFIXES };
    if prefixes.iter().any(|prefix| lower.contains(prefix) && word.len() > prefix.len() + 6) {
        return "[hidden]".to_string();
    }
    let bare = word.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '_' && c != '-');
    if bare.len() >= 28 && bare.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.') && bare.chars().any(|c| c.is_ascii_digit()) && !lower.contains("http") {
        return "[hidden]".to_string();
    }
    word.to_string()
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

fn set_env_text(kept: &mut Vec<(OsString, OsString)>, key: &str, value: &str) {
    kept.retain(|(name, _)| !name.to_string_lossy().eq_ignore_ascii_case(key));
    kept.push((OsString::from(key), OsString::from(value)));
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
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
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

    #[test]
    fn antigravity_login_stays_in_the_profile_folder_for_this_computer_and_for_another_profile() {
        let dir = std::env::temp_dir().join(format!("dream-cmd-profiles-agy-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let keychain = Arc::new(KeychainProvider::without_store());
        let state = ProfileState::open(&dir, keychain).unwrap();
        let machine = state.antigravity_login().unwrap();
        assert!(machine.gemini_dir.starts_with(&dir));
        assert!(machine.gemini_dir.ends_with(Path::new("machine").join("antigravity").join("gemini")));
        assert!(machine.app_data_dir.ends_with(Path::new("machine").join("antigravity").join("app-data")));
        assert!(machine.gemini_dir.is_dir());
        let mut kept = vec![(OsString::from("GEMINI_API_KEY"), OsString::from("secret"))];
        state.overlay("antigravity", &mut kept);
        assert!(kept.iter().any(|(name, value)| name.to_string_lossy() == "AGY_CLI_FORCE_FILE_TOKEN_STORAGE" && value.to_string_lossy() == "1"));
        let created = state.create("Work").unwrap();
        state.select(&created.id).unwrap();
        let work = state.antigravity_login().unwrap();
        assert_ne!(work.gemini_dir, machine.gemini_dir);
        assert!(work.gemini_dir.starts_with(&dir));
        assert!(work.gemini_dir.components().any(|part| part.as_os_str() == created.id.as_str()));
        let plan = sign_in_plan(&state, "antigravity");
        if crate::supervisor::antigravity::launch::default_program().is_file() {
            let plan = plan.unwrap();
            assert_eq!(&plan.args[..3], ["acp", "--login", "--gemini-dir"]);
            assert_eq!(plan.args[3], work.gemini_dir.display().to_string());
            assert_eq!(plan.args[4], "--app-data-dir");
            assert_eq!(plan.args[5], work.app_data_dir.display().to_string());
            assert!(plan.strip_tokens);
            assert!(plan.extra.iter().any(|(key, value)| *key == "AGY_CLI_FORCE_FILE_TOKEN_STORAGE" && value == "1"));
        } else {
            assert_eq!(plan.unwrap_err(), "Antigravity CLI (agy) is not installed");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn sign_in_text_keeps_a_url_and_drops_a_token() {
        let shown = public_text("Open \u{1b}[32mhttps://claude.ai/login?code=ABCD-1234\u{1b}[0m\n token github_pat_11AAAAAAAAsecretvalue\n ops_1234567890abcdefghij\n");
        assert!(shown.contains("https://claude.ai/login?code=ABCD-1234"));
        assert!(!shown.contains("github_pat_"));
        assert!(!shown.contains("ops_1234567890abcdefghij"));
        assert!(shown.contains("[hidden]"));
        assert_eq!(json_string_field(r#"{"loggedIn":true,"email":"ada@example.com"}"#, "email").as_deref(), Some("ada@example.com"));
    }

    #[test]
    fn the_sign_in_link_is_the_first_https_address_and_nothing_else_is_opened() {
        let printed = "I1229 11:40:24.735214 1 browser.go:58] consumerOAuth: starting OAuth flow\nOpen this link in a browser to log in with Google:\nhttps://accounts.google.com/o/oauth2/auth?access_type=offline&client_id=1.apps.googleusercontent.com&scope=a+b\nThen paste the authorization code, or the full URL of the page you land on, and press Enter:";
        assert_eq!(
            first_https_url(printed).as_deref(),
            Some("https://accounts.google.com/o/oauth2/auth?access_type=offline&client_id=1.apps.googleusercontent.com&scope=a+b")
        );
        assert_eq!(first_https_url("Visit (https://example.com/device).").as_deref(), Some("https://example.com/device"));
        // a link the CLI prints that is not https, or not a web address at all, is never opened
        assert_eq!(first_https_url("http://example.com/x"), None);
        assert_eq!(first_https_url("file:///C:/Windows/System32/calc.exe"), None);
        assert_eq!(first_https_url("javascript:alert(1)"), None);
        assert_eq!(first_https_url("https://"), None);
        assert_eq!(first_https_url("no link here"), None);
        // a link in the CLI's own log lines is not the sign-in link
        let logged = "I1229 11:40:24.735214 1 oauth.go:12] GET https://oauth2.googleapis.com/token\nhttps://accounts.google.com/o/oauth2/auth?x=1";
        assert_eq!(first_https_url(&without_log_lines(logged)).as_deref(), Some("https://accounts.google.com/o/oauth2/auth?x=1"));
        // and a link whose random part holds `sk-` or `ops_` is still shown, where a bare token of that kind is not
        let tricky = public_text("https://accounts.google.com/o/oauth2/auth?code_challenge=ab12sk-Zq9XvLm03&state=ops_Kd83jQwe92\nsk-abcdefghijklmnop");
        assert!(tricky.contains("code_challenge=ab12sk-Zq9XvLm03&state=ops_Kd83jQwe92"));
        assert!(tricky.contains("[hidden]"));
    }

    #[test]
    fn a_pasted_authorization_code_is_one_bounded_line() {
        assert_eq!(clean_sign_in_code("  4/0AbCd-xyz  ").as_deref(), Ok("4/0AbCd-xyz"));
        let page = "http://localhost:8085/?state=s&code=4/0AbCd&scope=email";
        assert_eq!(clean_sign_in_code(page).as_deref(), Ok(page));
        assert!(clean_sign_in_code("   ").is_err());
        assert!(clean_sign_in_code("one\ntwo").is_err(), "a second line would answer a later prompt");
        assert!(clean_sign_in_code("a\u{0}b").is_err());
        assert!(clean_sign_in_code(&"x".repeat(4_001)).is_err());
    }

    #[test]
    fn a_code_or_a_link_open_is_refused_when_no_sign_in_is_running() {
        assert!(submit_sign_in_code("antigravity", "4/0AbCd").unwrap_err().contains("not running"));
        assert!(open_sign_in_link("antigravity").unwrap_err().contains("not running"));
        // only the CLI that asks for a code can be given one
        assert!(submit_sign_in_code("github", "4/0AbCd").is_err());
    }
}
