//! What a folder is made of, for the Map tab: how many files, in which folders and of which types (work order 93936b51).
//! Read only, inside the folder, no model call and no program started.
//!
//! It walks the folder the way the file search does (`fs_search::walk`): `.git`, `node_modules` and `target` folders, anything
//! the folder's own `.gitignore` names, and links are left out, and the walk stops at `MAX_SCAN` entries or `MAX_TIME`, saying so.
//! A layer is a top-level folder; the files that sit directly in the folder are the layer named "" (the window calls it "top level").

use std::collections::BTreeMap;
use std::path::Path;

use serde::Serialize;

use super::fs::{open_root, FsError};
use super::fs_search::walk;

mod imports;
pub use imports::MapImports;

/// The most layers, second-level folders per layer and file types returned.
const MAX_LAYERS: usize = 30;
const MAX_INSIDE: usize = 8;
const MAX_TYPES: usize = 12;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MapCount {
    pub name: String,
    pub files: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MapLayer {
    /// The top-level folder; "" for the files directly in the folder.
    pub name: String,
    /// Files in it, at any depth.
    pub files: usize,
    /// Its largest subfolders, with the files in each.
    pub inside: Vec<MapCount>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MapFiles {
    pub total: usize,
    /// Largest first.
    pub layers: Vec<MapLayer>,
    /// File types by extension (lower case, no dot; "(none)" for a file with none), most files first.
    pub types: Vec<MapCount>,
    /// More layers or types existed than are returned, or the walk stopped early (`notices` says which).
    pub truncated: bool,
    pub notices: Vec<String>,
}

fn extension_of(rel: &str) -> String {
    let name = rel.rsplit('/').next().unwrap_or(rel);
    match name.rfind('.') {
        Some(at) if at > 0 && at + 1 < name.len() => name[at + 1..].to_lowercase(),
        _ => "(none)".to_string(),
    }
}

fn largest(counts: BTreeMap<String, usize>, max: usize) -> (Vec<MapCount>, bool) {
    let mut all: Vec<MapCount> = counts.into_iter().map(|(name, files)| MapCount { name, files }).collect();
    // most files first; the name settles a tie, so the answer does not change from one read to the next
    all.sort_by(|a, b| b.files.cmp(&a.files).then_with(|| a.name.cmp(&b.name)));
    let cut = all.len() > max;
    all.truncate(max);
    (all, cut)
}

pub fn map_files_in(root: &Path) -> Result<MapFiles, FsError> {
    let root = open_root(root)?;
    let mut total = 0usize;
    // layer -> (files, subfolder -> files)
    let mut layers: BTreeMap<String, (usize, BTreeMap<String, usize>)> = BTreeMap::new();
    let mut types: BTreeMap<String, usize> = BTreeMap::new();
    let stopped = walk(&root, |rel, _| {
        total += 1;
        *types.entry(extension_of(rel)).or_default() += 1;
        let mut parts = rel.split('/');
        let first = parts.next().unwrap_or("");
        let second = parts.next();
        let layer = layers.entry(if second.is_some() { first.to_string() } else { String::new() }).or_default();
        layer.0 += 1;
        // only a file at least two folders deep belongs to a subfolder of a layer; the one under "second" is a file when there is no third part
        if let (Some(sub), Some(_)) = (second, parts.next()) {
            *layer.1.entry(sub.to_string()).or_default() += 1;
        }
        true
    })?;
    let mut notices = Vec::new();
    if let Some(why) = stopped {
        notices.push(format!("The counts are partial: {why}."));
    }
    let mut layers: Vec<MapLayer> = layers
        .into_iter()
        .map(|(name, (files, inside))| MapLayer { name, files, inside: largest(inside, MAX_INSIDE).0 })
        .collect();
    layers.sort_by(|a, b| b.files.cmp(&a.files).then_with(|| a.name.cmp(&b.name)));
    let layers_cut = layers.len() > MAX_LAYERS;
    layers.truncate(MAX_LAYERS);
    let (types, types_cut) = largest(types, MAX_TYPES);
    if layers_cut || types_cut {
        notices.push("Only the largest folders and types are listed.".to_string());
    }
    Ok(MapFiles { total, layers, types, truncated: stopped.is_some() || layers_cut || types_cut, notices })
}

#[tauri::command]
pub async fn map_files(root: String) -> Result<MapFiles, FsError> {
    tauri::async_runtime::spawn_blocking(move || map_files_in(Path::new(&root)))
        .await
        .map_err(|e| FsError::Io(format!("reading did not finish: {e}")))?
}

/// The largest picture saved; a bigger one is refused.
pub const MAX_PNG_BYTES: usize = 20 * 1024 * 1024;

/// The bytes of a base64 text (standard alphabet, padding optional, line breaks ignored); None when it holds anything else.
fn decode_base64(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() / 4 * 3);
    let (mut bits, mut have) = (0u32, 0u32);
    for c in text.bytes().filter(|c| !matches!(c, b'\r' | b'\n' | b'=')) {
        let value = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        bits = (bits << 6) | u32::from(value);
        have += 6;
        if have >= 8 {
            have -= 8;
            out.push((bits >> have) as u8);
            bits &= (1 << have) - 1;
        }
    }
    Some(out)
}

/// The bytes of a PNG given as base64: refused when it is not base64, is larger than `MAX_PNG_BYTES`, or does not begin as a PNG does.
pub fn png_bytes(base64: &str) -> Result<Vec<u8>, String> {
    if base64.len() > MAX_PNG_BYTES / 3 * 4 + 8 {
        return Err("the picture is too large to save".to_string());
    }
    let bytes = decode_base64(base64).ok_or("the picture is not valid base64")?;
    if !bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err("it is not a PNG picture".to_string());
    }
    Ok(bytes)
}

/// Asks where to save, then writes the picture there: the owner chooses the place in the system's own dialog, as for the diagnostics.
/// None when the owner closed the dialog.
#[tauri::command]
pub async fn map_save_png(png_base64: String) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let bytes = png_bytes(&png_base64)?;
        let Some(target) = rfd::FileDialog::new().set_title("Save the map as a picture").set_file_name("dream-command-map.png").add_filter("PNG picture", &["png"]).save_file() else { return Ok(None) };
        std::fs::write(&target, bytes).map_err(|e| e.to_string())?;
        Ok(Some(target.to_string_lossy().into_owned()))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The imports of the folder's source files, grouped into layers (see `imports`).
#[tauri::command]
pub async fn map_imports(root: String) -> Result<MapImports, FsError> {
    tauri::async_runtime::spawn_blocking(move || imports::map_imports_in(Path::new(&root)))
        .await
        .map_err(|e| FsError::Io(format!("reading did not finish: {e}")))?
}

#[cfg(test)]
mod tests;
