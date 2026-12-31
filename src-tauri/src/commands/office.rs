//! Reads an Excel (`.xlsx`) or Word (`.docx`) file into plain data the Files viewer can show.
//!
//! These files are zip archives of XML. This reads the archive and the few parts it needs, and returns text:
//! the cells of each sheet, or the headings, paragraphs, list items and tables of a document. It runs no macro,
//! follows no link, opens no other part (pictures, embedded objects) and starts no program, and the viewer
//! never gets markup from it, only strings.
//!
//! What it does not cover: the `.xls` and `.doc` formats; formatting (fonts, colours, bold); formulas (the value
//! last saved is shown); dates, which Excel stores as numbers and which appear as numbers; zip64 archives and
//! encrypted files, which are refused with a message. A sheet is cut at `MAX_SHEET_ROWS` rows and
//! `MAX_COLUMNS` columns, a document at `MAX_BLOCKS` blocks, and a part that unpacks past `limit` bytes is refused
//! (a small file that unpacks to a huge one).

use std::io::Read;

use flate2::read::DeflateDecoder;
use serde::Serialize;

/// The most rows kept per sheet (the header row and the first 1,000 below it); the sheet says how many it has.
pub const MAX_SHEET_ROWS: usize = 1_001;
/// The most columns kept per row.
pub const MAX_COLUMNS: usize = 100;
/// The most blocks (paragraphs, headings, list items, tables) kept of a document.
pub const MAX_BLOCKS: usize = 5_000;
/// The most bytes one part of the archive may unpack to.
pub const MAX_PART_BYTES: u64 = 50 * 1024 * 1024;

const DAMAGED: &str = "it is not a valid Office file (it is damaged, or not a zip archive)";
const TOO_BIG: &str = "a part of it is too large once unpacked";

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum FsOffice {
    Sheets { sheets: Vec<OfficeSheet> },
    Document { blocks: Vec<OfficeBlock>, truncated: bool },
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OfficeSheet {
    pub name: String,
    /// The first row is the header. Cut at `MAX_SHEET_ROWS`.
    pub rows: Vec<Vec<String>>,
    /// Rows the sheet has, header included, so the viewer can say how many were left out.
    pub total_rows: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum OfficeBlock {
    Paragraph { text: String },
    Heading { level: u8, text: String },
    ListItem { text: String },
    Table { rows: Vec<Vec<String>> },
}

/// Reads `bytes` as the Office file the extension says it is (`xlsx` or `docx`).
pub fn parse(extension: &str, bytes: &[u8], limit: u64) -> Result<FsOffice, String> {
    let zip = Zip::open(bytes)?;
    match extension {
        "xlsx" => read_xlsx(&zip, limit),
        "docx" => read_docx(&zip, limit),
        _ => Err("it is not an Excel or Word file".to_string()),
    }
}

// ---- the zip archive ------------------------------------------------------------------------------------------

struct ZipEntry {
    name: String,
    method: u16,
    encrypted: bool,
    packed: usize,
    offset: usize,
}

struct Zip<'a> {
    bytes: &'a [u8],
    entries: Vec<ZipEntry>,
}

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(bytes.get(at..at.checked_add(2)?)?.try_into().ok()?))
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at.checked_add(4)?)?.try_into().ok()?))
}

impl<'a> Zip<'a> {
    /// Reads the table of contents at the end of the archive.
    fn open(bytes: &'a [u8]) -> Result<Zip<'a>, String> {
        let last = bytes.len().checked_sub(22).ok_or(DAMAGED)?;
        let first = last.saturating_sub(65_535);
        let end = (first..=last).rev().find(|&at| bytes[at..].starts_with(&[0x50, 0x4b, 0x05, 0x06])).ok_or(DAMAGED)?;
        let count = u16_at(bytes, end + 10).ok_or(DAMAGED)?;
        let table = u32_at(bytes, end + 16).ok_or(DAMAGED)?;
        if count == 0xFFFF || table == 0xFFFF_FFFF {
            return Err("it is a zip64 archive, which this viewer does not read".to_string());
        }
        let mut at = table as usize;
        let mut entries = Vec::new();
        for _ in 0..count {
            if u32_at(bytes, at) != Some(0x0201_4b50) {
                return Err(DAMAGED.to_string());
            }
            let flags = u16_at(bytes, at + 8).ok_or(DAMAGED)?;
            let name_len = u16_at(bytes, at + 28).ok_or(DAMAGED)? as usize;
            let extra_len = u16_at(bytes, at + 30).ok_or(DAMAGED)? as usize;
            let comment_len = u16_at(bytes, at + 32).ok_or(DAMAGED)? as usize;
            let name = bytes.get(at + 46..at + 46 + name_len).ok_or(DAMAGED)?;
            entries.push(ZipEntry {
                name: String::from_utf8_lossy(name).into_owned(),
                method: u16_at(bytes, at + 10).ok_or(DAMAGED)?,
                encrypted: flags & 1 == 1,
                packed: u32_at(bytes, at + 20).ok_or(DAMAGED)? as usize,
                offset: u32_at(bytes, at + 42).ok_or(DAMAGED)? as usize,
            });
            at += 46 + name_len + extra_len + comment_len;
        }
        Ok(Zip { bytes, entries })
    }

    /// One part of the archive as text, or `None` when the archive has no part of that name.
    fn text(&self, name: &str, limit: u64) -> Result<Option<String>, String> {
        let Some(entry) = self.entries.iter().find(|e| e.name == name) else { return Ok(None) };
        if entry.encrypted {
            return Err("it is encrypted".to_string());
        }
        let bytes = self.bytes;
        if u32_at(bytes, entry.offset) != Some(0x0403_4b50) {
            return Err(DAMAGED.to_string());
        }
        let name_len = u16_at(bytes, entry.offset + 26).ok_or(DAMAGED)? as usize;
        let extra_len = u16_at(bytes, entry.offset + 28).ok_or(DAMAGED)? as usize;
        let start = entry.offset + 30 + name_len + extra_len;
        let data = bytes.get(start..start.checked_add(entry.packed).ok_or(DAMAGED)?).ok_or(DAMAGED)?;
        let mut out = Vec::new();
        match entry.method {
            0 => out.extend_from_slice(data),
            8 => {
                DeflateDecoder::new(data).take(limit + 1).read_to_end(&mut out).map_err(|_| DAMAGED.to_string())?;
            }
            _ => return Err("it uses a compression this viewer does not read".to_string()),
        }
        if out.len() as u64 > limit {
            return Err(TOO_BIG.to_string());
        }
        Ok(Some(String::from_utf8_lossy(&out).into_owned()))
    }
}

// ---- the XML --------------------------------------------------------------------------------------------------

enum Ev<'a> {
    /// An opening tag: its name without a prefix, and the text of its attributes. A tag that closes itself is an
    /// `Open` followed at once by its `Close`.
    Open(&'a str, &'a str),
    Close(&'a str),
    Text(String),
}

fn local(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

/// Where the tag that starts at the beginning of `s` ends (the `>`), skipping a `>` inside a quoted value.
fn tag_end(s: &str) -> Option<usize> {
    let mut quote: Option<char> = None;
    for (at, c) in s.char_indices() {
        match (quote, c) {
            (None, '"' | '\'') => quote = Some(c),
            (Some(q), _) if c == q => quote = None,
            (None, '>') => return Some(at),
            _ => {}
        }
    }
    None
}

/// Walks the tags and text of an XML document. It expands only the five named entities and numbered ones, never
/// a declared entity, and reads no external file.
fn scan(xml: &str, on: &mut dyn FnMut(Ev)) {
    let mut rest = xml;
    while !rest.is_empty() {
        let Some(at) = rest.find('<') else {
            on(Ev::Text(unescape(rest)));
            return;
        };
        if at > 0 {
            on(Ev::Text(unescape(&rest[..at])));
        }
        rest = &rest[at..];
        if let Some(after) = rest.strip_prefix("<!--") {
            rest = after.split_once("-->").map_or("", |(_, tail)| tail);
        } else if let Some(after) = rest.strip_prefix("<![CDATA[") {
            let (text, tail) = after.split_once("]]>").unwrap_or((after, ""));
            on(Ev::Text(text.to_string()));
            rest = tail;
        } else {
            let Some(end) = tag_end(rest) else { return };
            let inner = &rest[1..end];
            rest = &rest[end + 1..];
            if inner.starts_with('?') || inner.starts_with('!') {
                continue;
            }
            if let Some(name) = inner.strip_prefix('/') {
                on(Ev::Close(local(name.trim())));
                continue;
            }
            let closes = inner.ends_with('/');
            let inner = inner.strip_suffix('/').unwrap_or(inner);
            let (name, attrs) = inner.split_at(inner.find(char::is_whitespace).unwrap_or(inner.len()));
            on(Ev::Open(local(name), attrs));
            if closes {
                on(Ev::Close(local(name)));
            }
        }
    }
}

fn unescape(text: &str) -> String {
    if !text.contains('&') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let named = rest.find(';').filter(|&end| end <= 10).and_then(|end| {
            let entity = &rest[1..end];
            let c = match entity {
                "lt" => Some('<'),
                "gt" => Some('>'),
                "amp" => Some('&'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                _ => match entity.strip_prefix("#x").or_else(|| entity.strip_prefix("#X")) {
                    Some(hex) => u32::from_str_radix(hex, 16).ok().and_then(char::from_u32),
                    None => entity.strip_prefix('#').and_then(|d| d.parse::<u32>().ok()).and_then(char::from_u32),
                },
            };
            c.map(|c| (c, end))
        });
        match named {
            Some((c, end)) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// The value of attribute `key`, ignoring any prefix on its name (`r:id` is `id`).
fn attr(attrs: &str, key: &str) -> Option<String> {
    let mut rest = attrs;
    loop {
        rest = rest.trim_start();
        let eq = rest.find('=')?;
        let name = rest[..eq].trim();
        let after = rest[eq + 1..].trim_start();
        let quote = after.chars().next().filter(|c| *c == '"' || *c == '\'')?;
        let body = &after[1..];
        let close = body.find(quote)?;
        if local(name) == key {
            return Some(unescape(&body[..close]));
        }
        rest = &body[close + 1..];
    }
}

// ---- Excel ----------------------------------------------------------------------------------------------------

/// Reads the strings that cells point at, in order.
fn shared_strings(xml: &str) -> Vec<String> {
    let (mut strings, mut current) = (Vec::new(), String::new());
    let (mut in_t, mut in_phonetic) = (false, false);
    scan(xml, &mut |ev| match ev {
        Ev::Open("si", _) => current.clear(),
        Ev::Open("rPh", _) => in_phonetic = true,
        Ev::Close("rPh") => in_phonetic = false,
        Ev::Open("t", _) => in_t = true,
        Ev::Close("t") => in_t = false,
        Ev::Text(text) if in_t && !in_phonetic => current.push_str(&text),
        Ev::Close("si") => strings.push(std::mem::take(&mut current)),
        _ => {}
    });
    strings
}

/// "AB12" is column 27 (zero-based).
fn column_of(cell: &str) -> usize {
    let n = cell.chars().take_while(char::is_ascii_alphabetic).fold(0usize, |n, c| n.saturating_mul(26).saturating_add(c.to_ascii_uppercase() as usize - 'A' as usize + 1));
    n.saturating_sub(1)
}

#[derive(Default)]
struct SheetReader<'a> {
    shared: &'a [String],
    rows: Vec<Vec<String>>,
    total: usize,
    row: Vec<String>,
    column: usize,
    kind: String,
    value: String,
    in_value: bool,
}

impl SheetReader<'_> {
    fn event(&mut self, ev: Ev) {
        match ev {
            Ev::Open("row", attrs) => {
                let number = attr(attrs, "r").and_then(|r| r.parse::<usize>().ok()).unwrap_or(self.total + 1);
                // A row left out of the file is an empty row.
                while self.rows.len() + 1 < number && self.rows.len() < MAX_SHEET_ROWS {
                    self.rows.push(Vec::new());
                }
                self.total = self.total.max(number);
                self.row = Vec::new();
            }
            Ev::Close("row") => {
                if self.rows.len() < MAX_SHEET_ROWS {
                    self.rows.push(std::mem::take(&mut self.row));
                }
            }
            Ev::Open("c", attrs) => {
                self.column = attr(attrs, "r").map_or(self.row.len(), |r| column_of(&r));
                self.kind = attr(attrs, "t").unwrap_or_default();
                self.value.clear();
            }
            Ev::Open("v" | "t", _) => self.in_value = true,
            Ev::Close("v" | "t") => self.in_value = false,
            Ev::Text(text) if self.in_value => self.value.push_str(&text),
            Ev::Close("c") => {
                let text = match self.kind.as_str() {
                    "s" => self.value.trim().parse::<usize>().ok().and_then(|i| self.shared.get(i)).cloned().unwrap_or_default(),
                    "b" => (if self.value.trim() == "1" { "TRUE" } else { "FALSE" }).to_string(),
                    _ => std::mem::take(&mut self.value),
                };
                if self.column < MAX_COLUMNS {
                    if self.row.len() <= self.column {
                        self.row.resize(self.column + 1, String::new());
                    }
                    self.row[self.column] = text;
                }
            }
            _ => {}
        }
    }
}

fn read_xlsx(zip: &Zip, limit: u64) -> Result<FsOffice, String> {
    let workbook = zip.text("xl/workbook.xml", limit)?.ok_or("it has no workbook (it is not an Excel file)")?;
    let (mut sheets, mut targets) = (Vec::<(String, String)>::new(), Vec::<(String, String)>::new());
    scan(&workbook, &mut |ev| {
        if let Ev::Open("sheet", attrs) = ev {
            sheets.push((attr(attrs, "name").unwrap_or_default(), attr(attrs, "id").unwrap_or_default()));
        }
    });
    if let Some(rels) = zip.text("xl/_rels/workbook.xml.rels", limit)? {
        scan(&rels, &mut |ev| {
            if let Ev::Open("Relationship", attrs) = ev {
                targets.push((attr(attrs, "Id").unwrap_or_default(), attr(attrs, "Target").unwrap_or_default()));
            }
        });
    }
    let shared = zip.text("xl/sharedStrings.xml", limit)?.map(|xml| shared_strings(&xml)).unwrap_or_default();
    let mut out = Vec::new();
    for (name, id) in sheets {
        let target = targets.iter().find(|(rid, _)| *rid == id).map(|(_, t)| t.as_str()).unwrap_or_default();
        let path = match target.strip_prefix('/') {
            Some(absolute) => absolute.to_string(),
            None => format!("xl/{target}"),
        };
        let mut reader = SheetReader { shared: &shared, ..Default::default() };
        if let Some(xml) = zip.text(&path, limit)? {
            scan(&xml, &mut |ev| reader.event(ev));
        }
        out.push(OfficeSheet { name, rows: reader.rows, total_rows: reader.total });
    }
    Ok(FsOffice::Sheets { sheets: out })
}

// ---- Word -----------------------------------------------------------------------------------------------------

#[derive(Default)]
struct DocReader {
    blocks: Vec<OfficeBlock>,
    truncated: bool,
    text: String,
    heading: Option<u8>,
    listed: bool,
    in_paragraph: bool,
    in_properties: bool,
    in_text: bool,
    depth: usize,
    table: Vec<Vec<String>>,
    row: Vec<String>,
    cell: String,
}

fn heading_level(style: &str) -> Option<u8> {
    if style == "Title" {
        return Some(1);
    }
    style.strip_prefix("Heading").and_then(|n| n.parse::<u8>().ok()).filter(|n| *n >= 1).map(|n| n.min(6))
}

impl DocReader {
    fn push(&mut self, block: OfficeBlock) {
        if self.blocks.len() < MAX_BLOCKS {
            self.blocks.push(block);
        } else {
            self.truncated = true;
        }
    }

    fn event(&mut self, ev: Ev) {
        match ev {
            Ev::Open("tbl", _) => {
                self.depth += 1;
                if self.depth == 1 {
                    self.table.clear();
                }
            }
            Ev::Open("tr", _) if self.depth == 1 => self.row.clear(),
            Ev::Open("tc", _) if self.depth == 1 => self.cell.clear(),
            Ev::Open("p", _) => {
                self.text.clear();
                self.heading = None;
                self.listed = false;
                self.in_paragraph = true;
            }
            Ev::Open("pPr", _) => self.in_properties = true,
            Ev::Close("pPr") => self.in_properties = false,
            Ev::Open("pStyle", attrs) if self.in_paragraph => self.heading = attr(attrs, "val").and_then(|s| heading_level(&s)),
            Ev::Open("numPr", _) if self.in_paragraph => self.listed = true,
            Ev::Open("t", _) => self.in_text = true,
            Ev::Close("t") => self.in_text = false,
            Ev::Open("tab", _) if self.in_paragraph && !self.in_properties => self.text.push('\t'),
            Ev::Open("br" | "cr", _) if self.in_paragraph && !self.in_properties => self.text.push(' '),
            Ev::Text(text) if self.in_text => self.text.push_str(&text),
            Ev::Close("p") => {
                self.in_paragraph = false;
                let text = std::mem::take(&mut self.text);
                if text.is_empty() {
                    return;
                }
                if self.depth > 0 {
                    if !self.cell.is_empty() {
                        self.cell.push('\n');
                    }
                    self.cell.push_str(&text);
                } else if let Some(level) = self.heading {
                    self.push(OfficeBlock::Heading { level, text });
                } else if self.listed {
                    self.push(OfficeBlock::ListItem { text });
                } else {
                    self.push(OfficeBlock::Paragraph { text });
                }
            }
            Ev::Close("tc") if self.depth == 1 => self.row.push(std::mem::take(&mut self.cell)),
            Ev::Close("tr") if self.depth == 1 => self.table.push(std::mem::take(&mut self.row)),
            Ev::Close("tbl") => {
                self.depth = self.depth.saturating_sub(1);
                if self.depth == 0 && !self.table.is_empty() {
                    let rows = std::mem::take(&mut self.table);
                    self.push(OfficeBlock::Table { rows });
                }
            }
            _ => {}
        }
    }
}

fn read_docx(zip: &Zip, limit: u64) -> Result<FsOffice, String> {
    let document = zip.text("word/document.xml", limit)?.ok_or("it has no document (it is not a Word file)")?;
    let mut reader = DocReader::default();
    scan(&document, &mut |ev| reader.event(ev));
    Ok(FsOffice::Document { blocks: reader.blocks, truncated: reader.truncated })
}

#[cfg(test)]
mod tests;
