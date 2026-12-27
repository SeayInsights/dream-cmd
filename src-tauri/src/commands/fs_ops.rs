//! Making, renaming and deleting files and folders from the file tree (work order 17cc0d46). They use the checks of `fs`: a path is
//! relative to the folder, is checked on its text, and is resolved on disk and refused if it ends up outside the folder.
//!
//! What these add:
//! - Create and rename never replace anything: a name that is taken is refused. The name of a new thing is one name (no separator),
//!   and a rename may move into another folder of the same folder, which must already exist.
//! - Delete is permanent (there is no recycle bin behind it), so the window asks first. It never deletes the folder itself, never a
//!   `.git` folder, and a link is removed as a link and its target is left alone.

use std::fs;
use std::path::{Path, PathBuf};

use super::fs::{check_rel, io_error, open_root, resolve, FsError};

/// A file or a folder to make.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NewKind {
    File,
    Directory,
}

/// A place for a new name: the folder it goes in, resolved on disk inside the root, and the name itself.
fn place_for(root: &Path, rel: &str) -> Result<(PathBuf, String), FsError> {
    check_rel(rel, false)?;
    let normalized = rel.replace('\\', "/");
    let (parent, name) = match normalized.rsplit_once('/') {
        Some((parent, name)) => (parent.to_string(), name.to_string()),
        None => (String::new(), normalized),
    };
    if name.is_empty() || name == "." || name.trim() != name || name.ends_with('.') {
        return Err(FsError::PathRefused(format!("{name:?} is not a name a file can have")));
    }
    let (_, parent_full) = resolve(root, &parent, true)?;
    if !parent_full.is_dir() {
        return Err(FsError::NotADirectory("the folder to put it in does not exist".into()));
    }
    let target = parent_full.join(&name);
    // a name that is already there, even a broken link, is not replaced
    if fs::symlink_metadata(&target).is_ok() {
        return Err(FsError::Conflict(format!("\"{rel}\" already exists; nothing was changed")));
    }
    Ok((target, name))
}

/// Makes an empty file, or a folder, at `path`. The folder it goes in must exist; the name must be free.
pub fn create(root: &Path, path: &str, kind: NewKind) -> Result<(), FsError> {
    let (target, _) = place_for(root, path)?;
    let label = format!("\"{path}\"");
    match kind {
        NewKind::File => fs::OpenOptions::new().write(true).create_new(true).open(&target).map(|_| ()).map_err(|e| io_error(&label, e)),
        NewKind::Directory => fs::create_dir(&target).map_err(|e| io_error(&label, e)),
    }
}

/// Renames or moves `from` to `to` (both relative to the folder). Refused when `to` exists, and for the folder itself.
pub fn rename(root: &Path, from: &str, to: &str) -> Result<(), FsError> {
    let (source_joined, _) = resolve(root, from, false)?;
    let (target, _) = place_for(root, to)?;
    // a folder cannot be moved into itself
    let source_real = fs::symlink_metadata(&source_joined).map_err(|e| io_error(&format!("\"{from}\""), e))?;
    if source_real.is_dir() {
        let source_path = source_joined.canonicalize().map_err(|e| io_error(&format!("\"{from}\""), e))?;
        if target.starts_with(&source_path) {
            return Err(FsError::PathRefused("a folder cannot be moved into itself".into()));
        }
    }
    fs::rename(&source_joined, &target).map_err(|e| io_error(&format!("\"{from}\""), e))
}

/// Deletes a file, a link (not what it points at) or a folder with everything in it. Permanent. Never the folder itself, never `.git`.
pub fn delete(root: &Path, path: &str) -> Result<(), FsError> {
    let label = format!("\"{path}\"");
    let (joined, full) = resolve(root, path, false)?;
    let last = Path::new(&path.replace('\\', "/")).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    if last == ".git" || full.file_name().is_some_and(|n| n == ".git") {
        return Err(FsError::PathRefused("a .git folder is the repository's history, and is not deleted from here".into()));
    }
    if full == open_root(root)? {
        return Err(FsError::PathRefused("that is the folder itself".into()));
    }
    let meta = fs::symlink_metadata(&joined).map_err(|e| io_error(&label, e))?;
    if meta.file_type().is_symlink() {
        // a link to a folder is removed with remove_dir on Windows and remove_file elsewhere; try the one that fits
        return fs::remove_file(&joined).or_else(|_| fs::remove_dir(&joined)).map_err(|e| io_error(&label, e));
    }
    if meta.is_dir() {
        fs::remove_dir_all(&joined).map_err(|e| io_error(&label, e))
    } else {
        fs::remove_file(&joined).map_err(|e| io_error(&label, e))
    }
}

#[tauri::command]
pub async fn fs_create(root: String, path: String, kind: NewKind) -> Result<(), FsError> {
    tauri::async_runtime::spawn_blocking(move || create(Path::new(&root), &path, kind)).await.map_err(|e| FsError::Io(format!("creating did not finish: {e}")))?
}

#[tauri::command]
pub async fn fs_rename(root: String, from: String, to: String) -> Result<(), FsError> {
    tauri::async_runtime::spawn_blocking(move || rename(Path::new(&root), &from, &to)).await.map_err(|e| FsError::Io(format!("renaming did not finish: {e}")))?
}

/// Deletes for good. The window asks first.
#[tauri::command]
pub async fn fs_delete(root: String, path: String) -> Result<(), FsError> {
    tauri::async_runtime::spawn_blocking(move || delete(Path::new(&root), &path)).await.map_err(|e| FsError::Io(format!("deleting did not finish: {e}")))?
}
