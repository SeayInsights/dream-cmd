//! The imports of a folder's source files, for the Map tab's diagram (work order 4266599a). Read only, no model call, no program started.
//!
//! Every TypeScript, JavaScript, Rust and Python file the walk finds (up to `MAX_FILES`; the answer says when it stopped) is read and its
//! imports are found by reading its lines, not by running a compiler: `import … from`, `export … from`, `import "x"`, `require("x")` and
//! `import("x")` in TypeScript and JavaScript; `mod x;` and `use crate::…`, `use super::…`, `use self::…` in Rust; `import x` and
//! `from x import y` in Python. An import is kept when it names a file of the folder, and the line it is on is kept with it. A package
//! (`react`, `std`) is not a file of the folder and is left out, and so is a path the reading cannot resolve: a TypeScript path alias,
//! an import built in a string, a Rust `use` through a re-export, a Python package that is installed. Files are grouped into layers by
//! folder (the first two levels; the first three where two levels would put more than `SPLIT_OVER` files in one layer) and the layers
//! are put in rows, the ones nothing imports at the top.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::Path;

use serde::Serialize;

use crate::commands::fs::{open_root, FsError};
use crate::commands::fs_search::walk;

/// The most source files read.
pub const MAX_FILES: usize = 5_000;
/// A source file larger than this is not read (it is counted as skipped).
pub const MAX_FILE_BYTES: u64 = 1024 * 1024;
/// Examples kept for each link between two layers.
pub const EXAMPLES: usize = 6;
/// A layer of more files than this is split one folder level deeper.
pub const SPLIT_OVER: usize = 150;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportFile {
    pub path: String,
    pub layer: String,
    /// Imports of other files of the folder.
    pub imports: usize,
    /// Files of the folder that import this one.
    pub imported_by: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportLayer {
    /// A folder; "" for the files directly in the folder.
    pub name: String,
    pub files: usize,
    /// The row the diagram puts it in; 0 is the top.
    pub rank: usize,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ImportExample {
    pub from: String,
    /// 1-based line of the import in `from`.
    pub line: usize,
    pub to: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportLink {
    pub from: String,
    pub to: String,
    /// Files in `from` that import something in `to`, counted by pair of files.
    pub pairs: usize,
    pub examples: Vec<ImportExample>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MapImports {
    pub layers: Vec<ImportLayer>,
    pub links: Vec<ImportLink>,
    pub files: Vec<ImportFile>,
    /// Source files read.
    pub parsed: usize,
    /// Source files not read: too large, or unreadable.
    pub skipped: usize,
    pub truncated: bool,
    pub notices: Vec<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Lang {
    Js,
    Rust,
    Python,
}

fn lang_of(path: &str) -> Option<Lang> {
    match path.rsplit('.').next()? {
        "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" | "mts" | "cts" => Some(Lang::Js),
        "rs" => Some(Lang::Rust),
        "py" => Some(Lang::Python),
        _ => None,
    }
}

// ---- finding the imports in a file's text ---------------------------------------------------------------------

/// The text inside the quotes that open `after` (after spaces).
fn quoted(after: &str) -> Option<String> {
    let t = after.trim_start();
    let q = t.chars().next().filter(|c| matches!(c, '"' | '\'' | '`'))?;
    let body = &t[1..];
    Some(body[..body.find(q)?].to_string())
}

/// The quoted text after the last `from` in a line.
fn from_spec(line: &str) -> Option<String> {
    let mut end = line.len();
    while let Some(at) = line[..end].rfind("from") {
        let boundary = line[..at].chars().next_back().map_or(true, |c| !(c.is_alphanumeric() || c == '_' || c == '$'));
        if boundary {
            if let Some(spec) = quoted(&line[at + 4..]) {
                return Some(spec);
            }
        }
        end = at;
    }
    None
}

/// `require("x")` and `import("x")` anywhere in a line.
fn call_specs(line: &str, number: usize, out: &mut Vec<(usize, String)>) {
    for call in ["require(", "import("] {
        for (at, _) in line.match_indices(call) {
            if line[..at].chars().next_back().is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '$' || c == '.') {
                continue;
            }
            if let Some(spec) = quoted(&line[at + call.len()..]) {
                out.push((number, spec));
            }
        }
    }
}

/// The module names a TypeScript or JavaScript file imports, with the line each is on (a multi-line import is on the line it starts).
pub fn js_specs(text: &str) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    let mut pending: Option<usize> = None;
    let mut in_comment = false;
    for (index, raw) in text.lines().enumerate() {
        let number = index + 1;
        let t = raw.trim_start();
        if in_comment {
            in_comment = !t.contains("*/");
            continue;
        }
        if t.starts_with("/*") && !t.contains("*/") {
            in_comment = true;
            continue;
        }
        if t.starts_with("//") || t.starts_with('*') {
            continue;
        }
        if let Some(start) = pending {
            if let Some(spec) = from_spec(t) {
                out.push((start, spec));
                pending = None;
            } else if t.contains('}') {
                pending = None;
            }
            continue;
        }
        let is_import = ["import ", "import{", "import*", "import\"", "import'"].iter().any(|p| t.starts_with(p));
        let is_export = ["export {", "export{", "export type {", "export *"].iter().any(|p| t.starts_with(p));
        if is_import || is_export || t.starts_with("export ") {
            if let Some(spec) = from_spec(t) {
                out.push((number, spec));
                continue;
            }
            if is_import {
                if let Some(spec) = quoted(&t["import".len()..]) {
                    out.push((number, spec));
                    continue;
                }
            }
            if (is_import || is_export) && t.contains('{') && !t.contains('}') {
                pending = Some(number);
                continue;
            }
        }
        call_specs(t, number, &mut out);
    }
    out
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RustRef {
    /// `mod name;`
    Mod(String),
    /// `use a::b::c` (without any `{…}` group, glob or alias).
    Use(Vec<String>),
}

fn is_ident(text: &str) -> bool {
    !text.is_empty() && text.chars().all(|c| c.is_alphanumeric() || c == '_')
}

pub fn rust_refs(text: &str) -> Vec<(usize, RustRef)> {
    let mut out = Vec::new();
    for (index, raw) in text.lines().enumerate() {
        let mut t = raw.trim_start();
        if t.starts_with("//") {
            continue;
        }
        if let Some(rest) = t.strip_prefix("pub") {
            t = rest;
            if t.starts_with('(') {
                t = t.split_once(')').map_or("", |(_, after)| after);
            }
            t = t.trim_start();
        }
        if let Some(rest) = t.strip_prefix("mod ") {
            let name = rest.trim().trim_end_matches(';').trim();
            if rest.trim_end().ends_with(';') && is_ident(name) {
                out.push((index + 1, RustRef::Mod(name.to_string())));
            }
        } else if let Some(rest) = t.strip_prefix("use ") {
            let path = rest.split(['{', ';']).next().unwrap_or("");
            let path = path.split(" as ").next().unwrap_or("");
            let segments: Vec<String> = path.split("::").map(str::trim).filter(|s| !s.is_empty() && *s != "*").map(str::to_string).collect();
            if !segments.is_empty() {
                out.push((index + 1, RustRef::Use(segments)));
            }
        }
    }
    out
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PyRef {
    /// Leading dots of a relative import (`from ..a import b` is 2).
    pub dots: usize,
    pub module: String,
    /// Names after `import` in a `from` line.
    pub names: Vec<String>,
}

pub fn py_refs(text: &str) -> Vec<(usize, PyRef)> {
    let mut out = Vec::new();
    for (index, raw) in text.lines().enumerate() {
        let t = raw.trim_start();
        if let Some(rest) = t.strip_prefix("import ") {
            for part in rest.split(',') {
                if let Some(name) = part.split_whitespace().next().filter(|n| n.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '.')) {
                    out.push((index + 1, PyRef { dots: 0, module: name.to_string(), names: Vec::new() }));
                }
            }
        } else if let Some(rest) = t.strip_prefix("from ") {
            let Some((spec, names)) = rest.split_once(" import ") else { continue };
            let spec = spec.trim();
            let dots = spec.chars().take_while(|c| *c == '.').count();
            let module = spec[dots..].to_string();
            let names = names.trim().trim_start_matches('(').split(',').filter_map(|n| n.split_whitespace().next()).filter(|n| is_ident(n)).map(str::to_string).collect();
            out.push((index + 1, PyRef { dots, module, names }));
        }
    }
    out
}

// ---- turning an import into a file of the folder --------------------------------------------------------------

fn dir_of(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(dir, _)| dir)
}

fn join(dir: &str, rest: &str) -> String {
    if dir.is_empty() { rest.to_string() } else { format!("{dir}/{rest}") }
}

/// `a/./b/../c` is `a/c`; a path that climbs out of the folder is None.
fn normalize(path: &str) -> Option<String> {
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            other => parts.push(other),
        }
    }
    Some(parts.join("/"))
}

const JS_EXTENSIONS: [&str; 8] = ["ts", "tsx", "js", "jsx", "mjs", "cjs", "mts", "cts"];

fn resolve_js(from: &str, spec: &str, all: &HashSet<String>) -> Option<String> {
    if !spec.starts_with('.') {
        return None;
    }
    let spec = spec.split(['?', '#']).next().unwrap_or(spec);
    let base = normalize(&join(dir_of(from), spec))?;
    let mut tries = vec![base.clone()];
    // TypeScript writes the extension of the file it will become: `./a.js` is `a.ts` on disk
    if let Some(stem) = base.strip_suffix(".js").or_else(|| base.strip_suffix(".jsx")).or_else(|| base.strip_suffix(".mjs")) {
        tries.extend(["ts", "tsx", "mts"].iter().map(|e| format!("{stem}.{e}")));
    }
    tries.extend(JS_EXTENSIONS.iter().map(|e| format!("{base}.{e}")));
    tries.extend(JS_EXTENSIONS.iter().map(|e| format!("{base}/index.{e}")));
    tries.into_iter().find(|candidate| all.contains(candidate) && lang_of(candidate) == Some(Lang::Js))
}

fn stem_of(path: &str) -> &str {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.strip_suffix(".rs").unwrap_or(name)
}

/// The folder a Rust file's child modules live in: its own folder for `mod.rs`, `lib.rs` and `main.rs`, else a folder named after it.
fn module_dir(file: &str) -> String {
    match stem_of(file) {
        "mod" | "lib" | "main" => dir_of(file).to_string(),
        stem => join(dir_of(file), stem),
    }
}

fn first_rust_file(base: &str, segments: &[String], all: &HashSet<String>) -> Option<String> {
    for take in (1..=segments.len()).rev() {
        let path = join(base, &segments[..take].join("/"));
        for candidate in [format!("{path}.rs"), format!("{path}/mod.rs")] {
            if all.contains(&candidate) {
                return Some(candidate);
            }
        }
    }
    None
}

fn resolve_rust(from: &str, reference: &RustRef, all: &HashSet<String>) -> Option<String> {
    let found = match reference {
        RustRef::Mod(name) => first_rust_file(&module_dir(from), std::slice::from_ref(name), all),
        RustRef::Use(segments) => match segments.first()?.as_str() {
            "crate" => {
                let mut dir = dir_of(from).to_string();
                let root = loop {
                    if all.contains(&join(&dir, "lib.rs")) || all.contains(&join(&dir, "main.rs")) {
                        break dir;
                    }
                    if dir.is_empty() {
                        return None;
                    }
                    dir = dir_of(&dir).to_string();
                };
                first_rust_file(&root, &segments[1..], all)
            }
            "self" => first_rust_file(&module_dir(from), &segments[1..], all),
            "super" => {
                let mut dir = module_dir(from);
                let mut rest = &segments[..];
                while rest.first().map(String::as_str) == Some("super") {
                    dir = dir_of(&dir).to_string();
                    rest = &rest[1..];
                }
                // `use super::name` names something in the parent module: a child file of it, or else the parent module's own file
                first_rust_file(&dir, rest, all).or_else(|| {
                    let own = [format!("{dir}.rs"), format!("{dir}/mod.rs")];
                    own.into_iter().find(|c| !dir.is_empty() && all.contains(c))
                })
            }
            _ => None,
        },
    };
    found.filter(|file| file != from)
}

fn resolve_python(from: &str, reference: &PyRef, all: &HashSet<String>) -> Vec<String> {
    let path = reference.module.replace('.', "/");
    let bases: Vec<String> = if reference.dots == 0 {
        // from the folder itself, and from the importing file's own folder (a script run from there)
        vec![String::new(), dir_of(from).to_string()]
    } else {
        let mut dir = dir_of(from).to_string();
        for _ in 1..reference.dots {
            dir = dir_of(&dir).to_string();
        }
        vec![dir]
    };
    let mut out: Vec<String> = Vec::new();
    for base in bases {
        let package = join(&base, &path);
        let mut found_here = false;
        for name in &reference.names {
            for candidate in [format!("{}/{name}.py", package.trim_end_matches('/')), format!("{}/{name}/__init__.py", package.trim_end_matches('/'))] {
                if all.contains(&candidate) && !out.contains(&candidate) {
                    out.push(candidate);
                    found_here = true;
                }
            }
        }
        if reference.module.is_empty() {
            continue;
        }
        if !found_here {
            for candidate in [format!("{package}.py"), format!("{package}/__init__.py")] {
                if all.contains(&candidate) && !out.contains(&candidate) {
                    out.push(candidate);
                    found_here = true;
                }
            }
        }
        if found_here {
            break;
        }
    }
    out.retain(|file| file != from);
    out
}

// ---- layers ---------------------------------------------------------------------------------------------------

fn layer_at(path: &str, depth: usize) -> String {
    let dirs: Vec<&str> = dir_of(path).split('/').filter(|d| !d.is_empty()).collect();
    dirs[..dirs.len().min(depth)].join("/")
}

fn layers_for(paths: &[String]) -> HashMap<String, String> {
    let mut at_two: BTreeMap<String, usize> = BTreeMap::new();
    for path in paths {
        *at_two.entry(layer_at(path, 2)).or_default() += 1;
    }
    paths
        .iter()
        .map(|path| {
            let two = layer_at(path, 2);
            let layer = if at_two[&two] > SPLIT_OVER { layer_at(path, 3) } else { two };
            (path.clone(), layer)
        })
        .collect()
}

/// Rows for the layers: the layers nothing else imports first, then the ones only they import, and so on. A cycle is broken at the
/// layer that imports the most and is imported the least of those left.
fn rank_layers(names: &[String], links: &BTreeMap<(String, String), usize>) -> HashMap<String, usize> {
    let mut left: Vec<&String> = names.iter().collect();
    let mut rank = HashMap::new();
    let mut row = 0;
    while !left.is_empty() {
        let incoming = |name: &String, among: &[&String]| links.iter().filter(|((from, to), _)| to == name && from != name && among.contains(&from)).count();
        let outgoing = |name: &String, among: &[&String]| links.iter().filter(|((from, to), _)| from == name && to != name && among.contains(&to)).count();
        let mut tops: Vec<&String> = left.iter().copied().filter(|name| incoming(name, &left) == 0).collect();
        if tops.is_empty() {
            let broken = left.iter().copied().max_by_key(|name| (outgoing(name, &left) as i64 - incoming(name, &left) as i64, std::cmp::Reverse((*name).clone()))).unwrap();
            tops.push(broken);
        }
        for name in &tops {
            rank.insert((*name).clone(), row);
        }
        left.retain(|name| !tops.contains(name));
        row += 1;
    }
    rank
}

// ---- the whole folder -----------------------------------------------------------------------------------------

pub fn map_imports_in(root: &Path) -> Result<MapImports, FsError> {
    let root = open_root(root)?;
    let mut all: HashSet<String> = HashSet::new();
    let mut sources: Vec<(String, Lang)> = Vec::new();
    let mut more_sources = false;
    let stopped = walk(&root, |rel, _| {
        all.insert(rel.to_string());
        if let Some(lang) = lang_of(rel) {
            if sources.len() < MAX_FILES {
                sources.push((rel.to_string(), lang));
            } else {
                more_sources = true;
            }
        }
        true
    })?;
    sources.sort_by(|a, b| a.0.cmp(&b.0));

    let (mut parsed, mut skipped) = (0usize, 0usize);
    // (from file, to file) -> first line
    let mut pairs: BTreeMap<(String, String), usize> = BTreeMap::new();
    for (path, lang) in &sources {
        let full = root.join(path);
        let bytes = match fs::metadata(&full) {
            Ok(meta) if meta.len() <= MAX_FILE_BYTES => fs::read(&full).ok(),
            _ => None,
        };
        let Some(bytes) = bytes else {
            skipped += 1;
            continue;
        };
        // a file that is not UTF-8 is read as far as it is text, lossily, rather than dropped
        let text = String::from_utf8_lossy(&bytes);
        parsed += 1;
        let mut found: Vec<(usize, String)> = Vec::new();
        match lang {
            Lang::Js => found.extend(js_specs(&text).into_iter().filter_map(|(line, spec)| resolve_js(path, &spec, &all).map(|to| (line, to)))),
            Lang::Rust => found.extend(rust_refs(&text).into_iter().filter_map(|(line, reference)| resolve_rust(path, &reference, &all).map(|to| (line, to)))),
            Lang::Python => {
                for (line, reference) in py_refs(&text) {
                    found.extend(resolve_python(path, &reference, &all).into_iter().map(|to| (line, to)));
                }
            }
        }
        for (line, to) in found {
            if &to != path {
                pairs.entry((path.clone(), to)).and_modify(|first| *first = (*first).min(line)).or_insert(line);
            }
        }
    }

    let paths: Vec<String> = sources.iter().map(|(p, _)| p.clone()).collect();
    let layer_of = layers_for(&paths);
    let mut files: HashMap<&str, (usize, usize)> = paths.iter().map(|p| (p.as_str(), (0, 0))).collect();
    let mut link_counts: BTreeMap<(String, String), usize> = BTreeMap::new();
    let mut link_examples: BTreeMap<(String, String), Vec<ImportExample>> = BTreeMap::new();
    for ((from, to), line) in &pairs {
        if let Some(entry) = files.get_mut(from.as_str()) {
            entry.0 += 1;
        }
        if let Some(entry) = files.get_mut(to.as_str()) {
            entry.1 += 1;
        }
        let (Some(a), Some(b)) = (layer_of.get(from), layer_of.get(to)) else { continue };
        if a == b {
            continue;
        }
        let key = (a.clone(), b.clone());
        *link_counts.entry(key.clone()).or_default() += 1;
        let examples = link_examples.entry(key).or_default();
        if examples.len() < EXAMPLES {
            examples.push(ImportExample { from: from.clone(), line: *line, to: to.clone() });
        }
    }

    let mut layer_files: BTreeMap<String, usize> = BTreeMap::new();
    for layer in layer_of.values() {
        *layer_files.entry(layer.clone()).or_default() += 1;
    }
    let names: Vec<String> = layer_files.keys().cloned().collect();
    let rank = rank_layers(&names, &link_counts);
    let mut layers: Vec<ImportLayer> = layer_files.iter().map(|(name, files)| ImportLayer { name: name.clone(), files: *files, rank: rank[name] }).collect();
    layers.sort_by(|a, b| a.rank.cmp(&b.rank).then_with(|| b.files.cmp(&a.files)).then_with(|| a.name.cmp(&b.name)));
    let links = link_counts
        .into_iter()
        .map(|((from, to), pairs)| ImportLink { examples: link_examples.remove(&(from.clone(), to.clone())).unwrap_or_default(), from, to, pairs })
        .collect();
    let mut file_list: Vec<ImportFile> = paths.iter().map(|path| ImportFile { path: path.clone(), layer: layer_of[path].clone(), imports: files[path.as_str()].0, imported_by: files[path.as_str()].1 }).collect();
    file_list.sort_by(|a, b| (b.imports + b.imported_by).cmp(&(a.imports + a.imported_by)).then_with(|| a.path.cmp(&b.path)));

    let mut notices = Vec::new();
    if more_sources {
        notices.push(format!("Only the first {MAX_FILES} source files were read."));
    }
    if let Some(why) = stopped {
        notices.push(format!("The folder was not read to its end: {why}."));
    }
    if skipped > 0 {
        notices.push(format!("{skipped} source files were too large or could not be read."));
    }
    Ok(MapImports { layers, links, files: file_list, parsed, skipped, truncated: more_sources || stopped.is_some(), notices })
}

#[cfg(test)]
mod tests;
