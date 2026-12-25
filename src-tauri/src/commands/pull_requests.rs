//! Open pull requests for the folder that is open, read with a fixed `gh` invocation.
//! The webview sends a directory. It does not send a program, arguments, or a shell command.

use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

const LIMIT: usize = 40;
const BODY_CHARS: usize = 2_000;
const STDOUT_LIMIT: usize = 512 * 1024;
const STDERR_LIMIT: usize = 8 * 1024;
const TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OpenPullRequest {
    pub number: u64,
    pub title: String,
    pub url: String,
    pub head: String,
    pub base: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PullRequestFile {
    pub path: String,
    pub additions: u64,
    pub deletions: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PullRequestDetail {
    pub number: u64,
    pub title: String,
    pub url: String,
    pub head: String,
    pub base: String,
    pub body: String,
    pub additions: u64,
    pub deletions: u64,
    pub files: Vec<PullRequestFile>,
}

#[derive(Deserialize)]
struct GhListed {
    number: u64,
    title: String,
    url: String,
    #[serde(rename = "headRefName")]
    head: String,
    #[serde(rename = "baseRefName")]
    base: String,
}

#[derive(Deserialize)]
struct GhFile {
    path: String,
    additions: u64,
    deletions: u64,
}

#[derive(Deserialize)]
struct GhDetail {
    number: u64,
    title: String,
    url: String,
    #[serde(rename = "headRefName")]
    head: String,
    #[serde(rename = "baseRefName")]
    base: String,
    body: Option<String>,
    additions: u64,
    deletions: u64,
    files: Vec<GhFile>,
}

fn folder(repo: &str) -> Result<&Path, String> {
    let path = Path::new(repo);
    if repo.trim().is_empty() || !path.is_dir() {
        return Err("Open a project folder to see its pull requests.".into());
    }
    Ok(path)
}

fn github_url(value: &str) -> String {
    let ok = value.starts_with("https://github.com/") && !value.chars().any(|ch| ch.is_whitespace() || ch.is_control());
    if ok { value.to_string() } else { String::new() }
}

fn clip(text: &str, max: usize) -> String {
    let mut end = text.len().min(max);
    while !text.is_char_boundary(end) { end -= 1; }
    text[..end].to_string()
}

fn read_limit(mut source: impl Read, limit: usize) -> String {
    let mut data = Vec::new();
    let mut chunk = [0u8; 16 * 1024];
    loop {
        match source.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                let room = limit.saturating_sub(data.len());
                if room == 0 { break; }
                data.extend_from_slice(&chunk[..n.min(room)]);
            }
        }
    }
    String::from_utf8_lossy(&data).trim().to_string()
}

/// Runs `gh` with the exact arguments given. No shell, and the directory is only the working directory.
fn gh(dir: &Path, args: &[&str]) -> Result<String, String> {
    let mut command = Command::new("gh");
    command
        .current_dir(dir)
        .args(args)
        .env("GH_PROMPT_DISABLED", "1")
        .env("GH_NO_UPDATE_NOTIFIER", "1")
        .env("NO_COLOR", "1")
        .env_remove("GH_FORCE_TTY")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    let mut child = command.spawn().map_err(|error| {
        if error.kind() == std::io::ErrorKind::NotFound {
            "GitHub CLI (gh) is not installed, so this folder's pull requests cannot be read.".into()
        } else {
            error.to_string()
        }
    })?;
    let stdout = child.stdout.take().ok_or("could not read gh")?;
    let stderr = child.stderr.take().ok_or("could not read gh")?;
    let out_thread = std::thread::spawn(move || read_limit(stdout, STDOUT_LIMIT));
    let err_thread = std::thread::spawn(move || read_limit(stderr, STDERR_LIMIT));
    let started = Instant::now();
    let status = loop {
        if started.elapsed() > TIMEOUT {
            let _ = child.kill();
            let _ = child.wait();
            return Err("GitHub CLI took too long.".into());
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => std::thread::sleep(Duration::from_millis(40)),
            Err(error) => return Err(error.to_string()),
        }
    };
    let stdout = out_thread.join().unwrap_or_default();
    let stderr = err_thread.join().unwrap_or_default();
    if !status.success() {
        let message = if stderr.is_empty() { "GitHub CLI could not read pull requests for this folder.".into() } else { clip(&stderr, 400) };
        return Err(message);
    }
    Ok(stdout)
}

/// `gh` paints its JSON when it decides the output is a terminal. The color codes are not part of the JSON.
fn uncolor(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\u{1b}' && chars.peek() == Some(&'[') {
            chars.next();
            for next in chars.by_ref() {
                if next.is_ascii_alphabetic() { break; }
            }
            continue;
        }
        out.push(ch);
    }
    out
}

fn listed(text: &str) -> Result<Vec<OpenPullRequest>, String> {
    let rows: Vec<GhListed> = serde_json::from_str(&uncolor(text)).map_err(|_| "GitHub CLI returned a pull request list that could not be read.".to_string())?;
    Ok(rows.into_iter().take(LIMIT).map(|row| OpenPullRequest {
        number: row.number,
        title: clip(&row.title, 200),
        url: github_url(&row.url),
        head: clip(&row.head, 200),
        base: clip(&row.base, 200),
    }).collect())
}

fn detailed(text: &str) -> Result<PullRequestDetail, String> {
    let row: GhDetail = serde_json::from_str(&uncolor(text)).map_err(|_| "GitHub CLI returned a pull request that could not be read.".to_string())?;
    Ok(PullRequestDetail {
        number: row.number,
        title: clip(&row.title, 200),
        url: github_url(&row.url),
        head: clip(&row.head, 200),
        base: clip(&row.base, 200),
        body: clip(row.body.as_deref().unwrap_or("").trim(), BODY_CHARS),
        additions: row.additions,
        deletions: row.deletions,
        files: row.files.into_iter().take(LIMIT).map(|file| PullRequestFile {
            path: clip(&file.path, 300),
            additions: file.additions,
            deletions: file.deletions,
        }).collect(),
    })
}

#[tauri::command]
pub async fn repo_pull_requests(repo: String) -> Result<Vec<OpenPullRequest>, String> {
    let dir = folder(&repo)?.to_path_buf();
    tokio::task::spawn_blocking(move || {
        let text = gh(&dir, &["pr", "list", "--state", "open", "--limit", "40", "--json", "number,title,url,headRefName,baseRefName"])?;
        listed(&text)
    }).await.map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn repo_pull_request(repo: String, number: u64) -> Result<PullRequestDetail, String> {
    if number == 0 { return Err("That pull request number is not valid.".into()); }
    let dir = folder(&repo)?.to_path_buf();
    let id = number.to_string();
    tokio::task::spawn_blocking(move || {
        let text = gh(&dir, &["pr", "view", &id, "--json", "number,title,url,body,headRefName,baseRefName,additions,deletions,files"])?;
        detailed(&text)
    }).await.map_err(|error| error.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_keeps_open_pull_requests_and_drops_a_url_that_is_not_github() {
        let rows = listed(r#"[{"number":4,"title":"Import","url":"https://github.com/SeayInsights/dream-cmd/pull/4","headRefName":"feat/import","baseRefName":"main"},{"number":9,"title":"Nope","url":"http://example.com/pr","headRefName":"x","baseRefName":"main"}]"#).unwrap();
        assert_eq!(rows[0].url, "https://github.com/SeayInsights/dream-cmd/pull/4");
        assert_eq!(rows[1].url, "");
        assert_eq!(rows[0].head, "feat/import");
        let colored = listed("\u{1b}[1;37m[\u{1b}[m\u{1b}[1;37m]\u{1b}[m").unwrap();
        assert!(colored.is_empty());
    }

    #[test]
    fn a_detail_keeps_the_body_and_files() {
        let item = detailed(r#"{"number":4,"title":"Import","url":"https://github.com/SeayInsights/dream-cmd/pull/4","headRefName":"feat/import","baseRefName":"main","body":"Bring files in.","additions":3,"deletions":1,"files":[{"path":"src/a.ts","additions":3,"deletions":1}]}"#).unwrap();
        assert_eq!(item.body, "Bring files in.");
        assert_eq!(item.files[0].path, "src/a.ts");
        assert_eq!(item.additions, 3);
    }
}
