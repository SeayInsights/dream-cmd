//! Finding files by name and finding text in files, for quick open and the search box (work order dbc4abd3). Read only, inside the
//! folder, with the checks of `fs` for the folder itself.
//!
//! What a walk leaves out: `.git`, `node_modules` and `target` folders, anything the folder's own `.gitignore` names (a simple reading:
//! one name or glob per line, a leading `/` anchors it to the folder, a trailing `/` means folders only, `#` comments, no `!`
//! exceptions and no ignore files in subfolders), and links, which are listed by `fs_list` and never followed here. A walk reads at
//! most `MAX_SCAN` entries and stops after `MAX_TIME`; the answer says when it stopped early.
//!
//! Text search reads only files up to `MAX_SEARCH_FILE` bytes that are text (no NUL in the first bytes, valid UTF-8) and says how many
//! it skipped for size. A search is a plain, case-insensitive match of the text typed: no pattern language.

use std::fs;
use std::io::Read;
use std::path::Path;
use std::time::{Duration, Instant};

use serde::Serialize;

use super::fs::{open_root, FsError};

const SKIPPED: [&str; 3] = [".git", "node_modules", "target"];
pub const MAX_SCAN: usize = 100_000;
pub const MAX_TIME: Duration = Duration::from_secs(4);
pub const MAX_SEARCH_FILE: u64 = 1024 * 1024;
const MAX_HITS: usize = 200;
const MAX_LINE: usize = 240;
const MAX_NAMES: usize = 60;

/// One line of a `.gitignore`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Rule {
    pattern: String,
    anchored: bool,
    folders_only: bool,
}

fn parse_gitignore(text: &str) -> Vec<Rule> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#') && !line.starts_with('!'))
        .map(|line| {
            let folders_only = line.ends_with('/');
            let trimmed = line.trim_end_matches('/');
            let anchored = trimmed.starts_with('/') || trimmed.contains('/');
            Rule { pattern: trimmed.trim_start_matches('/').to_string(), anchored, folders_only }
        })
        .filter(|rule| !rule.pattern.is_empty())
        .collect()
}

/// `*` matches any run of characters inside one name, `?` one character.
fn glob(pattern: &[char], name: &[char]) -> bool {
    match (pattern.first(), name.first()) {
        (None, None) => true,
        (Some('*'), _) => glob(&pattern[1..], name) || (!name.is_empty() && glob(pattern, &name[1..])),
        (Some('?'), Some(_)) => glob(&pattern[1..], &name[1..]),
        (Some(p), Some(n)) if p == n => glob(&pattern[1..], &name[1..]),
        _ => false,
    }
}

fn ignored(rules: &[Rule], rel: &str, is_dir: bool) -> bool {
    let name = rel.rsplit('/').next().unwrap_or(rel);
    rules.iter().any(|rule| {
        if rule.folders_only && !is_dir {
            return false;
        }
        let pattern: Vec<char> = rule.pattern.chars().collect();
        let target: Vec<char> = if rule.anchored { rel.chars().collect() } else { name.chars().collect() };
        glob(&pattern, &target)
    })
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileMatches {
    /// Paths from the folder, best match first.
    pub paths: Vec<String>,
    /// More matched than are returned, or the walk stopped early (see `notices`).
    pub truncated: bool,
    pub notices: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Hit {
    pub path: String,
    /// 1-based.
    pub line: usize,
    pub text: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TextMatches {
    pub hits: Vec<Hit>,
    pub truncated: bool,
    pub files_read: usize,
    pub notices: Vec<String>,
}

/// Every file under the folder, as relative paths with `/`, in no particular order. `stopped` says the walk ended before it finished.
pub(crate) fn walk(root: &Path, mut visit: impl FnMut(&str, &Path) -> bool) -> Result<Option<&'static str>, FsError> {
    let rules = fs::read_to_string(root.join(".gitignore")).map(|t| parse_gitignore(&t)).unwrap_or_default();
    let started = Instant::now();
    let mut scanned = 0usize;
    let mut stack = vec![String::new()];
    while let Some(dir) = stack.pop() {
        let entries = match fs::read_dir(if dir.is_empty() { root.to_path_buf() } else { root.join(&dir) }) {
            Ok(entries) => entries,
            Err(_) => continue,
        };
        for entry in entries.flatten() {
            scanned += 1;
            if scanned > MAX_SCAN {
                return Ok(Some("the folder has more entries than were read"));
            }
            if scanned % 256 == 0 && started.elapsed() > MAX_TIME {
                return Ok(Some("the walk took too long and was stopped"));
            }
            let name = entry.file_name().to_string_lossy().to_string();
            let Ok(kind) = entry.file_type() else { continue };
            let rel = if dir.is_empty() { name.clone() } else { format!("{dir}/{name}") };
            if kind.is_symlink() {
                continue;
            }
            if kind.is_dir() {
                if SKIPPED.contains(&name.as_str()) || ignored(&rules, &rel, true) {
                    continue;
                }
                stack.push(rel);
            } else if kind.is_file() && !ignored(&rules, &rel, false) && !visit(&rel, &entry.path()) {
                return Ok(None);
            }
        }
    }
    Ok(None)
}

/// A rank for a match of `query` in `path` (lower is better), or None. Every character of the query must appear in order; a query that is
/// a piece of the file's own name ranks first, then one that is a piece of the path, then the scattered ones; shorter paths first.
fn rank(path: &str, query: &str) -> Option<(u8, usize)> {
    let lower = path.to_lowercase();
    let name = lower.rsplit('/').next().unwrap_or(&lower);
    let kind = if name.contains(query) {
        0
    } else if lower.contains(query) {
        1
    } else {
        let mut wanted = query.chars();
        let mut next = wanted.next();
        for c in lower.chars() {
            if Some(c) == next {
                next = wanted.next();
            }
        }
        if next.is_some() {
            return None;
        }
        2
    };
    Some((kind, path.len()))
}

/// The files whose names match `query`, best first.
pub fn find(root: &Path, query: &str) -> Result<FileMatches, FsError> {
    let root = open_root(root)?;
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return Ok(FileMatches { paths: Vec::new(), truncated: false, notices: Vec::new() });
    }
    let mut found: Vec<((u8, usize), String)> = Vec::new();
    let stopped = walk(&root, |rel, _| {
        if let Some(rank) = rank(rel, &query) {
            found.push((rank, rel.to_string()));
        }
        true
    })?;
    found.sort();
    let truncated = found.len() > MAX_NAMES || stopped.is_some();
    found.truncate(MAX_NAMES);
    Ok(FileMatches { paths: found.into_iter().map(|(_, p)| p).collect(), truncated, notices: stopped.map(|s| vec![s.to_string()]).unwrap_or_default() })
}

/// The lines of the files that contain `needle`, a plain case-insensitive match.
pub fn search(root: &Path, needle: &str) -> Result<TextMatches, FsError> {
    let root = open_root(root)?;
    let needle = needle.trim().to_lowercase();
    if needle.is_empty() {
        return Ok(TextMatches { hits: Vec::new(), truncated: false, files_read: 0, notices: Vec::new() });
    }
    let mut hits: Vec<Hit> = Vec::new();
    let (mut files_read, mut too_large) = (0usize, 0usize);
    let mut full = false;
    let stopped = walk(&root, |rel, path| {
        let Ok(meta) = fs::metadata(path) else { return true };
        if meta.len() > MAX_SEARCH_FILE {
            too_large += 1;
            return true;
        }
        let mut bytes = Vec::with_capacity(meta.len() as usize);
        if fs::File::open(path).and_then(|f| f.take(MAX_SEARCH_FILE + 1).read_to_end(&mut bytes)).is_err() {
            return true;
        }
        if bytes.iter().take(8192).any(|b| *b == 0) {
            return true;
        }
        let Ok(text) = String::from_utf8(bytes) else { return true };
        files_read += 1;
        for (index, line) in text.lines().enumerate() {
            if line.to_lowercase().contains(&needle) {
                let shown: String = line.trim().chars().take(MAX_LINE).collect();
                hits.push(Hit { path: rel.to_string(), line: index + 1, text: shown });
                if hits.len() >= MAX_HITS {
                    full = true;
                    return false;
                }
            }
        }
        true
    })?;
    hits.sort_by(|a, b| a.path.cmp(&b.path).then(a.line.cmp(&b.line)));
    let mut notices: Vec<String> = stopped.map(|s| vec![s.to_string()]).unwrap_or_default();
    if too_large > 0 {
        notices.push(format!("{too_large} file{} over {} KiB {} not read.", if too_large == 1 { "" } else { "s" }, MAX_SEARCH_FILE / 1024, if too_large == 1 { "was" } else { "were" }));
    }
    Ok(TextMatches { truncated: full || stopped.is_some(), hits, files_read, notices })
}

#[tauri::command]
pub async fn fs_find(root: String, query: String) -> Result<FileMatches, FsError> {
    tauri::async_runtime::spawn_blocking(move || find(Path::new(&root), &query)).await.map_err(|e| FsError::Io(format!("finding did not finish: {e}")))?
}

#[tauri::command]
pub async fn fs_search(root: String, text: String) -> Result<TextMatches, FsError> {
    tauri::async_runtime::spawn_blocking(move || search(Path::new(&root), &text)).await.map_err(|e| FsError::Io(format!("searching did not finish: {e}")))?
}
