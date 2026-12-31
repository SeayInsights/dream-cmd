//! Listing, reading and saving files in a folder the webview names, for the file tree and the editor.
//!
//! What this gives a script running in the webview: read and write any text file the user can, in any folder it
//! names. A shell (ADR 0013) can do that and more, so this adds no reach beyond the terminal; the boundary is the
//! webview's own content, as ADR 0014 says. The folder is a convenience that keeps a path relative and a mistake
//! contained, not a sandbox: the webview chooses it.
//!
//! What the functions do take care over, so the editor does not damage what it opens:
//! - A path is relative to the folder and is checked before the disk is touched: not empty, no NUL, not
//!   absolute, no drive letter, no `..`, and on Windows no `:` (an alternate data stream), no reserved device
//!   name (`NUL`, `CON`, `COM1`, ...) and `\` is a separator. Then the path is resolved on disk, links and
//!   junctions included, and refused if it ends up outside the folder.
//! - Only text is read: a file that is not valid UTF-8, or has a NUL byte, is refused, not shown with its bytes
//!   changed, because saving that would write the change back. A UTF-8 byte order mark is taken off the text and
//!   reported, so a save can put it back. Line endings are not touched here.
//! - A file is opened with a version (its size, its modified time and a hash of its bytes). A save names the
//!   version it was opened at and is refused if the file is different on disk now, so a build, an agent or another
//!   editor writing the file is never overwritten unseen. The hash is what catches a rewrite that keeps the size and
//!   puts the old modified time back (`rsync -t`, `cp -p` and `touch -r` can); a save reads the file again to
//!   check it. There is a short gap between that check and the replacement in which a write can still be lost; the
//!   check is made again just before.
//! - A save writes a new file beside the old one and renames it over: a failure leaves the old file whole, and
//!   a temporary file is removed. The price is that the file is a new one: other hard links to the old file, its
//!   alternate streams, owner and access list are not kept; its permissions are. A file that is itself a link is
//!   refused (a save would replace the link, not what it points at), and so is a read-only file.
//! - Listing reads one directory. `.git`, `node_modules` and `target` folders are left out unless asked for, and
//!   the response says which were left out. The list is cut at `MAX_ENTRIES` and says how many there were.
//!
//! What this does not cover: a file larger than `MAX_FILE_BYTES` is refused, not streamed; and the check that a
//! path stays inside the folder is made at one moment, so a link swapped in after it is checked is not caught.

use std::fmt;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::UNIX_EPOCH;

use serde::Serialize;

use super::office::{self, FsOffice};

/// The most entries a listing returns; the response says how many there were in all.
pub const MAX_ENTRIES: usize = 5000;

/// The largest file read or saved. The editor holds a file's text in memory, so this is a memory limit.
pub const MAX_FILE_BYTES: u64 = 10 * 1024 * 1024;

/// The most directory entries read before the listing stops and says so.
const MAX_SCAN: usize = 100_000;

/// Folders a listing leaves out unless it is asked for everything: version control and build output.
const SKIPPED: [&str; 3] = [".git", "node_modules", "target"];

#[derive(Debug)]
pub enum FsError {
    NotADirectory(String),
    NotFound(String),
    IsADirectory(String),
    PathRefused(String),
    TooLarge(String),
    NotText(String),
    Conflict(String),
    ReadOnly(String),
    Io(String),
}

impl fmt::Display for FsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FsError::NotADirectory(m)
            | FsError::NotFound(m)
            | FsError::IsADirectory(m)
            | FsError::TooLarge(m)
            | FsError::NotText(m)
            | FsError::Conflict(m)
            | FsError::ReadOnly(m)
            | FsError::Io(m) => f.write_str(m),
            FsError::PathRefused(why) => write!(f, "that path is not allowed: {why}"),
        }
    }
}

impl std::error::Error for FsError {}

impl FsError {
    /// A stable name for the kind of failure, which the webview matches on instead of reading the message.
    pub fn kind(&self) -> &'static str {
        match self {
            FsError::NotADirectory(_) => "notADirectory",
            FsError::NotFound(_) => "notFound",
            FsError::IsADirectory(_) => "isADirectory",
            FsError::PathRefused(_) => "pathRefused",
            FsError::TooLarge(_) => "tooLarge",
            FsError::NotText(_) => "notText",
            FsError::Conflict(_) => "conflict",
            FsError::ReadOnly(_) => "readOnly",
            FsError::Io(_) => "io",
        }
    }
}

/// Sent to the webview as `{"kind": ..., "message": ...}`.
impl Serialize for FsError {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut out = serializer.serialize_struct("FsError", 2)?;
        out.serialize_field("kind", self.kind())?;
        out.serialize_field("message", &self.to_string())?;
        out.end()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum FsKind {
    Directory,
    File,
    /// A symbolic link or junction. Listed, not followed.
    Link,
    Other,
}

#[derive(Debug, Clone, Serialize)]
pub struct FsEntry {
    pub name: String,
    pub kind: FsKind,
    /// Bytes, for a file; absent for anything else or when the system would not say.
    pub size: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct FsListing {
    /// Directories first, then the rest, each by name ignoring case; at most `MAX_ENTRIES`.
    pub entries: Vec<FsEntry>,
    /// True when `entries` is shorter than what was found.
    pub truncated: bool,
    /// How many entries were found (not counting the left-out folders), up to the scan limit.
    pub total: usize,
    /// Folders left out because they are skipped by default.
    pub hidden: Vec<String>,
    /// How this listing was made, where that changes what it shows.
    pub notices: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FsFile {
    /// The text, without a byte order mark.
    pub text: String,
    /// The file began with a UTF-8 byte order mark, which a save must write back.
    pub bom: bool,
    /// Bytes on disk, mark included.
    pub size: u64,
    /// An opaque token for the file as it was read; a save must name it.
    pub version: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct FsWritten {
    /// The version of the file as it is on disk after the save.
    pub version: String,
}

pub(crate) fn io_error(what: &str, error: std::io::Error) -> FsError {
    match error.kind() {
        std::io::ErrorKind::NotFound => FsError::NotFound(format!("{what} was not found")),
        std::io::ErrorKind::PermissionDenied => FsError::Io(format!("{what}: permission denied")),
        _ => FsError::Io(format!("{what}: {error}")),
    }
}

/// The folder, resolved: it must exist and be a directory.
pub(crate) fn open_root(root: &Path) -> Result<PathBuf, FsError> {
    let resolved = root.canonicalize().map_err(|_| FsError::NotADirectory("the folder does not exist".into()))?;
    if !resolved.is_dir() {
        return Err(FsError::NotADirectory("the folder is not a directory".into()));
    }
    Ok(resolved)
}

const WINDOWS_DEVICES: [&str; 7] = ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$", "CLOCK$"];

/// A Windows device name: `NUL`, `con.txt`, `COM1`, `lpt9.log`. Opening one reaches the device, not a file. The
/// numbered ones are refused with any digit, 0 and the superscripts included: Windows documents `COM¹` as reserved,
/// and a name that only might be one costs a refused file name, which is cheaper than a hung read.
fn is_windows_device(part: &str) -> bool {
    let stem = part.split('.').next().unwrap_or("").trim_end_matches(' ').to_uppercase();
    if WINDOWS_DEVICES.contains(&stem.as_str()) {
        return true;
    }
    let numbered = |prefix: &str| {
        stem.strip_prefix(prefix).is_some_and(|n| {
            let mut chars = n.chars();
            matches!((chars.next(), chars.next()), (Some('0'..='9' | '\u{b9}' | '\u{b2}' | '\u{b3}'), None))
        })
    };
    numbered("COM") || numbered("LPT")
}

/// A path the functions will resolve: relative, inside the folder, a file name. Checked on the text alone.
pub(crate) fn check_rel(rel: &str, allow_empty: bool) -> Result<(), FsError> {
    let refuse = |why: &str| Err(FsError::PathRefused(why.to_string()));
    if rel.is_empty() {
        return if allow_empty { Ok(()) } else { refuse("it is empty") };
    }
    if rel.contains('\0') {
        return refuse("it contains a NUL character");
    }
    let backslash_separates = cfg!(windows);
    let bytes = rel.as_bytes();
    if rel.starts_with('/') || (backslash_separates && rel.starts_with('\\')) || (bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':') {
        return refuse("it is not relative to the folder");
    }
    if cfg!(windows) && rel.contains(':') {
        return refuse("it contains a colon, which on Windows names a stream or a drive");
    }
    for part in rel.split(|c| c == '/' || (backslash_separates && c == '\\')) {
        if part == ".." {
            return refuse("it leaves the folder");
        }
        if cfg!(windows) && is_windows_device(part) {
            return refuse("it names a Windows device, not a file");
        }
    }
    Ok(())
}

/// The path on disk, with links resolved, and the proof that it is inside the folder.
pub(crate) fn resolve(root: &Path, rel: &str, allow_empty: bool) -> Result<(PathBuf, PathBuf), FsError> {
    check_rel(rel, allow_empty)?;
    let root = open_root(root)?;
    let joined = if rel.is_empty() { root.clone() } else { root.join(rel) };
    let full = joined.canonicalize().map_err(|e| io_error(&format!("\"{rel}\""), e))?;
    if !full.starts_with(&root) {
        return Err(FsError::PathRefused("it leaves the folder (a link points outside it)".into()));
    }
    Ok((joined, full))
}

/// FNV-1a over the bytes: fast enough for a file of ten megabytes, the same on every run (unlike the standard
/// library's hasher), and not meant to resist anyone: it tells a changed file from an unchanged one.
fn content_hash(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// The version of a file: its size, its modified time and a hash of its bytes, which a save compares to see whether
/// it changed. The time alone is not enough (a program can put the old time back, and some file systems keep only
/// whole seconds), and the size alone is not either.
fn version_of(meta: &fs::Metadata, hash: u64) -> String {
    let nanos = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_nanos()).unwrap_or(0);
    format!("{}-{}-{:016x}", meta.len(), nanos, hash)
}

/// The version of the file as it is on disk now. A file over the size limit cannot be one that was opened, so it is
/// given a version that no read produced, without reading it.
fn version_on_disk(path: &Path) -> std::io::Result<String> {
    let meta = fs::metadata(path)?;
    if meta.len() > MAX_FILE_BYTES {
        return Ok(format!("{}-too-large", meta.len()));
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    File::open(path)?.take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes)?;
    Ok(version_of(&meta, content_hash(&bytes)))
}

pub fn list(root: &Path, dir: &str, all: bool) -> Result<FsListing, FsError> {
    list_limited(root, dir, all, MAX_SCAN)
}

/// `list` with the scan limit as a parameter, so a test can reach the limit without a hundred thousand files.
fn list_limited(root: &Path, dir: &str, all: bool, max_scan: usize) -> Result<FsListing, FsError> {
    let (_, full) = resolve(root, dir, true)?;
    let label = if dir.is_empty() { "the folder".to_string() } else { format!("\"{dir}\"") };
    if !full.is_dir() {
        return Err(FsError::NotADirectory(format!("{label} is not a directory")));
    }
    let reader = fs::read_dir(&full).map_err(|e| io_error(&label, e))?;

    let mut entries: Vec<FsEntry> = Vec::new();
    let mut hidden: Vec<String> = Vec::new();
    let mut unreadable = 0usize;
    let mut scan_cut = false;
    for (scanned, item) in reader.enumerate() {
        if scanned >= max_scan {
            scan_cut = true;
            break;
        }
        let Ok(item) = item else {
            unreadable += 1;
            continue;
        };
        let Ok(name) = item.file_name().into_string() else {
            unreadable += 1;
            continue;
        };
        let kind = match item.file_type() {
            Ok(t) if t.is_symlink() => FsKind::Link,
            Ok(t) if t.is_dir() => FsKind::Directory,
            Ok(t) if t.is_file() => FsKind::File,
            _ => FsKind::Other,
        };
        if kind == FsKind::Directory && !all && SKIPPED.contains(&name.as_str()) {
            hidden.push(name);
            continue;
        }
        let size = if kind == FsKind::File { item.metadata().ok().map(|m| m.len()) } else { None };
        entries.push(FsEntry { name, kind, size });
    }

    entries.sort_by(|a, b| {
        let dir_first = (b.kind == FsKind::Directory).cmp(&(a.kind == FsKind::Directory));
        dir_first.then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())).then_with(|| a.name.cmp(&b.name))
    });
    hidden.sort();

    let total = entries.len();
    let truncated = total > MAX_ENTRIES || scan_cut;
    entries.truncate(MAX_ENTRIES);

    let mut notices = Vec::new();
    if !hidden.is_empty() {
        notices.push(format!("Left out: {} (folders skipped by default).", hidden.join(", ")));
    }
    if unreadable > 0 {
        let noun = if unreadable == 1 { "name that is" } else { "names that are" };
        notices.push(format!("{unreadable} {noun} not readable as text, or could not be read, left out."));
    }
    if scan_cut {
        notices.push(format!("This folder has more than {max_scan} entries; only the first {max_scan} were read."));
    }
    Ok(FsListing { entries, truncated, total, hidden, notices })
}

/// A picture as the window can show it: a `data:` URL, so nothing is fetched and the window needs no new permission.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FsImage {
    pub mime: String,
    pub data_url: String,
    /// Bytes on disk.
    pub size: u64,
}

/// The largest picture shown; a bigger one is refused, not cut.
pub const MAX_IMAGE_BYTES: u64 = 5 * 1024 * 1024;

fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = (u32::from(chunk[0]) << 16) | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8) | u32::from(*chunk.get(2).unwrap_or(&0));
        out.push(ALPHABET[(n >> 18) as usize & 63] as char);
        out.push(ALPHABET[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { ALPHABET[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { ALPHABET[n as usize & 63] as char } else { '=' });
    }
    out
}

/// The kind of picture the first bytes say it is. The file name is not trusted: a `.png` that is not a PNG is refused.
fn image_mime(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") { Some("image/png") }
    else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) { Some("image/jpeg") }
    else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") { Some("image/gif") }
    else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" { Some("image/webp") }
    else if bytes.starts_with(b"BM") { Some("image/bmp") }
    else if bytes.starts_with(&[0, 0, 1, 0]) { Some("image/x-icon") }
    else { None }
}

/// The bytes of a regular file inside the folder, refused when larger than `limit`. Read-only; the callers check what the bytes are.
fn read_limited(root: &Path, path: &str, limit: u64, what: &str) -> Result<Vec<u8>, FsError> {
    let (_, full) = resolve(root, path, false)?;
    let label = format!("\"{path}\"");
    let kind = fs::metadata(&full).map_err(|e| io_error(&label, e))?;
    if kind.is_dir() {
        return Err(FsError::IsADirectory(format!("{label} is a directory")));
    }
    if !kind.is_file() {
        return Err(FsError::PathRefused("it is not a regular file (a pipe, a device or a socket)".into()));
    }
    if kind.len() > limit {
        return Err(FsError::TooLarge(format!("{label} is {} bytes; the limit for {what} is {limit}", kind.len())));
    }
    let mut bytes = Vec::with_capacity(kind.len() as usize);
    (&mut File::open(&full).map_err(|e| io_error(&label, e))?).take(limit + 1).read_to_end(&mut bytes).map_err(|e| io_error(&label, e))?;
    if bytes.len() as u64 > limit {
        return Err(FsError::TooLarge(format!("{label} is larger than the limit of {limit} bytes for {what}")));
    }
    Ok(bytes)
}

/// Reads a picture for viewing. Read-only, inside the folder like `read`, and only a picture: PNG, JPEG, GIF, WebP, BMP or ICO by its first bytes.
pub fn read_image(root: &Path, path: &str) -> Result<FsImage, FsError> {
    let label = format!("\"{path}\"");
    let bytes = read_limited(root, path, MAX_IMAGE_BYTES, "a picture")?;
    let mime = image_mime(&bytes).ok_or_else(|| FsError::NotText(format!("{label} is not a picture this window can show")))?;
    Ok(FsImage { mime: mime.to_string(), data_url: format!("data:{mime};base64,{}", base64(&bytes)), size: bytes.len() as u64 })
}

/// A PDF as the window can show it: its bytes in base64, for a local blob. Nothing is fetched.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FsPdf {
    pub base64: String,
    pub size: u64,
}

/// The largest PDF shown; a bigger one is refused, not cut.
pub const MAX_PDF_BYTES: u64 = 20 * 1024 * 1024;

/// Reads a PDF for viewing: read-only, inside the folder like `read`, and only a file that begins `%PDF-`.
pub fn read_pdf(root: &Path, path: &str) -> Result<FsPdf, FsError> {
    let bytes = read_limited(root, path, MAX_PDF_BYTES, "a PDF")?;
    if !bytes.starts_with(b"%PDF-") {
        return Err(FsError::NotText(format!("\"{path}\" is not a PDF")));
    }
    Ok(FsPdf { base64: base64(&bytes), size: bytes.len() as u64 })
}

/// The largest Excel or Word file opened; a bigger one is refused, not cut.
pub const MAX_OFFICE_BYTES: u64 = 10 * 1024 * 1024;

/// Reads an Excel (`.xlsx`) or Word (`.docx`) file for viewing, as cells or as blocks of text (see `office`). Read-only
/// and inside the folder like `read`; the file name picks the kind and a file that is not that kind is refused.
pub fn read_office(root: &Path, path: &str) -> Result<FsOffice, FsError> {
    let extension = path.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    if !path.contains('.') || !matches!(extension.as_str(), "xlsx" | "docx") {
        return Err(FsError::NotText(format!("\"{path}\" is not an Excel or Word file this window can show")));
    }
    let bytes = read_limited(root, path, MAX_OFFICE_BYTES, "a spreadsheet or document")?;
    office::parse(&extension, &bytes, office::MAX_PART_BYTES).map_err(|why| FsError::NotText(format!("\"{path}\" cannot be shown: {why}")))
}

pub fn read(root: &Path, path: &str) -> Result<FsFile, FsError> {
    let (_, full) = resolve(root, path, false)?;
    let label = format!("\"{path}\"");
    // Asked before opening, from the metadata, which does not block: on Windows opening a directory as a file fails
    // with "access denied", which says nothing, and opening a named pipe waits for a writer for as long as it takes.
    let kind = fs::metadata(&full).map_err(|e| io_error(&label, e))?;
    if kind.is_dir() {
        return Err(FsError::IsADirectory(format!("{label} is a directory")));
    }
    if !kind.is_file() {
        return Err(FsError::PathRefused("it is not a regular file (a pipe, a device or a socket)".into()));
    }
    let mut file = File::open(&full).map_err(|e| io_error(&label, e))?;
    let meta = file.metadata().map_err(|e| io_error(&label, e))?;
    if meta.len() > MAX_FILE_BYTES {
        return Err(FsError::TooLarge(format!("{label} is {} bytes; the limit is {MAX_FILE_BYTES}", meta.len())));
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    // One byte more than the limit is read, so a file that grew since the size was taken is caught, not cut.
    (&mut file).take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes).map_err(|e| io_error(&label, e))?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return Err(FsError::TooLarge(format!("{label} is larger than the limit of {MAX_FILE_BYTES} bytes")));
    }
    if bytes.contains(&0) {
        return Err(FsError::NotText(format!("{label} has NUL bytes, so it is not text")));
    }
    let size = bytes.len() as u64;
    // The hash is of the bytes read, and the time and size are from the same open file, so the version describes
    // what the text came from; if the file changed between the two, a later save is refused, which is the safe way.
    let version = version_of(&meta, content_hash(&bytes));
    let bom = bytes.starts_with(b"\xEF\xBB\xBF");
    let body = if bom { bytes.split_off(3) } else { bytes };
    let text = String::from_utf8(body).map_err(|_| FsError::NotText(format!("{label} is not valid UTF-8 text")))?;
    Ok(FsFile { text, bom, size, version })
}

static TEMP_COUNTER: AtomicU32 = AtomicU32::new(0);

pub fn write(root: &Path, path: &str, text: &str, bom: bool, expected_version: &str) -> Result<FsWritten, FsError> {
    write_with(root, path, text, bom, expected_version, &|| {})
}

/// `write` with a function that runs after the new file is written and before it replaces the old one, so a test can
/// make a save fail at the point where a temporary file exists, and look at where it is.
fn write_with(root: &Path, path: &str, text: &str, bom: bool, expected_version: &str, before_replace: &dyn Fn()) -> Result<FsWritten, FsError> {
    let (joined, full) = resolve(root, path, false)?;
    let label = format!("\"{path}\"");
    let link = fs::symlink_metadata(&joined).map_err(|e| io_error(&label, e))?;
    if link.file_type().is_symlink() {
        return Err(FsError::PathRefused("it is a link, and a save would replace the link and not the file it points at".into()));
    }
    let meta = fs::metadata(&full).map_err(|e| io_error(&label, e))?;
    if meta.is_dir() {
        return Err(FsError::IsADirectory(format!("{label} is a directory")));
    }
    if !meta.is_file() {
        return Err(FsError::PathRefused("it is not a regular file (a pipe, a device or a socket)".into()));
    }
    let size = text.len() as u64 + if bom { 3 } else { 0 };
    if size > MAX_FILE_BYTES {
        return Err(FsError::TooLarge(format!("the text is {size} bytes; the limit is {MAX_FILE_BYTES}")));
    }
    if meta.permissions().readonly() {
        return Err(FsError::ReadOnly(format!("{label} is read-only")));
    }
    let changed = || FsError::Conflict(format!("{label} changed on disk since it was opened; nothing was saved"));
    if version_on_disk(&full).map_err(|e| io_error(&label, e))? != expected_version {
        return Err(changed());
    }

    let directory = full.parent().ok_or_else(|| FsError::Io(format!("{label} has no folder")))?;
    // Unique by the time and a counter; `create_new` below refuses a name that is somehow already taken. The name is
    // short and does not contain the file's own, so a file with a long name can be saved too.
    let stamp = std::time::SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let temp = directory.join(format!(".dcmd-{stamp}-{}.tmp", TEMP_COUNTER.fetch_add(1, Ordering::SeqCst)));

    let outcome = (|| -> Result<(), FsError> {
        let mut out = fs::OpenOptions::new().write(true).create_new(true).open(&temp).map_err(|e| io_error(&label, e))?;
        if bom {
            out.write_all(b"\xEF\xBB\xBF").map_err(|e| io_error(&label, e))?;
        }
        out.write_all(text.as_bytes()).map_err(|e| io_error(&label, e))?;
        out.sync_all().map_err(|e| io_error(&label, e))?;
        drop(out);
        fs::set_permissions(&temp, meta.permissions()).map_err(|e| io_error(&label, e))?;
        before_replace();
        // Look again just before replacing: this narrows, and does not close, the gap in which another write can be lost.
        if version_on_disk(&full).map_err(|e| io_error(&label, e))? != expected_version {
            return Err(changed());
        }
        fs::rename(&temp, &full).map_err(|e| io_error(&label, e))
    })();
    if let Err(error) = outcome {
        let _ = fs::remove_file(&temp);
        return Err(error);
    }
    let after = fs::metadata(&full).map_err(|e| io_error(&label, e))?;
    let mut written = Vec::with_capacity(text.len() + 3);
    if bom {
        written.extend_from_slice(b"\xEF\xBB\xBF");
    }
    written.extend_from_slice(text.as_bytes());
    Ok(FsWritten { version: version_of(&after, content_hash(&written)) })
}

#[tauri::command]
pub async fn fs_list(root: String, dir: String, all: bool) -> Result<FsListing, FsError> {
    tauri::async_runtime::spawn_blocking(move || list(Path::new(&root), &dir, all))
        .await
        .map_err(|e| FsError::Io(format!("listing did not finish: {e}")))?
}

#[tauri::command]
pub async fn fs_read(root: String, path: String) -> Result<FsFile, FsError> {
    tauri::async_runtime::spawn_blocking(move || read(Path::new(&root), &path))
        .await
        .map_err(|e| FsError::Io(format!("reading did not finish: {e}")))?
}

#[tauri::command]
pub async fn fs_read_image(root: String, path: String) -> Result<FsImage, FsError> {
    tauri::async_runtime::spawn_blocking(move || read_image(Path::new(&root), &path))
        .await
        .map_err(|e| FsError::Io(format!("reading did not finish: {e}")))?
}

#[tauri::command]
pub async fn fs_read_pdf(root: String, path: String) -> Result<FsPdf, FsError> {
    tauri::async_runtime::spawn_blocking(move || read_pdf(Path::new(&root), &path))
        .await
        .map_err(|e| FsError::Io(format!("reading did not finish: {e}")))?
}

#[tauri::command]
pub async fn fs_read_office(root: String, path: String) -> Result<FsOffice, FsError> {
    tauri::async_runtime::spawn_blocking(move || read_office(Path::new(&root), &path))
        .await
        .map_err(|e| FsError::Io(format!("reading did not finish: {e}")))?
}

#[tauri::command]
pub async fn fs_write(root: String, path: String, text: String, bom: bool, expected_version: String) -> Result<FsWritten, FsError> {
    tauri::async_runtime::spawn_blocking(move || write(Path::new(&root), &path, &text, bom, &expected_version))
        .await
        .map_err(|e| FsError::Io(format!("saving did not finish: {e}")))?
}

#[cfg(test)]
mod tests;
