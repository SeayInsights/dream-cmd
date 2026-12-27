//! Reading what `claude -p --output-format stream-json` prints: lines, and what each line means to a session.
//!
//! Nothing here starts a process or reads a clock. The shapes were recorded from the real CLI (2.1.330, ADR 0018) and
//! are kept as fixtures in `tests/fixtures/claude/`; a line this module does not know is `Other`, never a guess,
//! because a vendor adds line kinds without notice and a reader that stopped at the first new one would end the session.

use serde_json::Value;

/// The longest line taken. The CLI prints a whole tool result on one line, and its own limits on a result are far below
/// this; a line over it is refused by its size and the lines after it are still read.
pub const MAX_LINE_BYTES: usize = 16 * 1024 * 1024;

/// The longest reason a failed turn is given, in bytes (the supervisor cuts again to its own limit).
pub const MAX_REASON_BYTES: usize = 1000;

/// What the framer found at a line ending.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Frame {
    /// A complete line, without its line ending, and not blank.
    Line(String),
    /// A line over `MAX_LINE_BYTES`, of this many bytes. None of it was kept.
    TooLong { bytes: usize },
}

/// Cuts the bytes of a program's output into lines as they arrive. A chunk may end in the middle of a line and in the
/// middle of a character, so a line is decoded only when its end has arrived.
#[derive(Debug, Default)]
pub struct LineFramer {
    pending: Vec<u8>,
    /// Set once the line being read has passed the limit: its bytes are counted and dropped.
    skipped: Option<usize>,
}

impl LineFramer {
    pub fn new() -> LineFramer {
        LineFramer::default()
    }

    pub fn push(&mut self, chunk: &[u8]) -> Vec<Frame> {
        let mut out = Vec::new();
        let mut rest = chunk;
        while !rest.is_empty() {
            match rest.iter().position(|b| *b == b'\n') {
                Some(end) => {
                    self.take(&rest[..end]);
                    out.extend(self.line_ended());
                    rest = &rest[end + 1..];
                }
                None => {
                    self.take(rest);
                    break;
                }
            }
        }
        out
    }

    /// The end of the output: what was left without a line ending is a line of its own, so nothing a program printed is lost.
    pub fn finish(&mut self) -> Vec<Frame> {
        self.line_ended().into_iter().collect()
    }

    fn take(&mut self, bytes: &[u8]) {
        match &mut self.skipped {
            Some(n) => *n += bytes.len(),
            None => {
                if self.pending.len() + bytes.len() > MAX_LINE_BYTES {
                    self.skipped = Some(self.pending.len() + bytes.len());
                    self.pending = Vec::new();
                } else {
                    self.pending.extend_from_slice(bytes);
                }
            }
        }
    }

    fn line_ended(&mut self) -> Option<Frame> {
        if let Some(bytes) = self.skipped.take() {
            self.pending.clear();
            return Some(Frame::TooLong { bytes });
        }
        let mut bytes = std::mem::take(&mut self.pending);
        if bytes.last() == Some(&b'\r') {
            bytes.pop();
        }
        let line = String::from_utf8_lossy(&bytes).into_owned();
        if line.trim().is_empty() {
            None
        } else {
            Some(Frame::Line(line))
        }
    }
}

/// What one line means to a session.
#[derive(Debug, Clone, PartialEq)]
pub enum Incoming {
    /// The process says a turn has begun, and under which session id.
    Init { session_id: String },
    /// Words of the main agent's reply, as they stream.
    Text(String),
    /// The CLI's own word that a turn is over. `ok` is false for a failed or aborted turn, with the reason.
    /// `usage` is present only when this result carried token counts.
    Result { ok: bool, reason: Option<String>, usage: Option<crate::supervisor::usage::TurnUsage> },
    /// The session's own tool calls in one `assistant` line, in the order they were made: what the owner sees of work that was allowed
    /// without asking. A subagent's calls are not the session's.
    ToolUses(Vec<ToolUse>),
    /// The CLI asks the host whether a tool may run, and waits for the answer.
    PermissionRequest { request_id: String, tool: String, input: Value },
    /// The CLI withdraws a request it made (it is ending the turn, after an interrupt, so no answer is wanted any more).
    CancelRequest { request_id: String },
    /// A request of the CLI that is not about a tool, or is about a tool it does not name. It waits for an answer too, so it
    /// has to be refused by name.
    UnknownRequest { request_id: String, subtype: String },
    /// A request of the CLI that has no id, so no answer can be addressed to it. If the CLI waits for one, nothing can end the
    /// wait but ending the session, and a session must not go on silently with a CLI that waits for ever.
    UnanswerableRequest { why: String },
    /// The CLI's answer to a request this host made (an interrupt, for one).
    ControlResponse { request_id: String, ok: bool, error: Option<String> },
    /// Understood, and nothing a session needs from it.
    Other,
    /// Not a line this reader can use, and why.
    Unreadable { why: String },
}

/// One tool call, as little as the owner needs: the tool, a short redacted summary, and the file it names when it is one that changes
/// a file. What is being written or replaced is never kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolUse {
    pub tool: String,
    pub summary: Option<String>,
    pub file: Option<String>,
}

const SUMMARY_BYTES: usize = 160;

fn tool_uses_of(value: &Value) -> Incoming {
    if !matches!(value.get("parent_tool_use_id"), None | Some(Value::Null)) {
        return Incoming::Other;
    }
    let Some(blocks) = value.get("message").and_then(|m| m.get("content")).and_then(Value::as_array) else { return Incoming::Other };
    let uses: Vec<ToolUse> = blocks
        .iter()
        .filter(|b| b.get("type").and_then(Value::as_str) == Some("tool_use"))
        .filter_map(|b| {
            let tool = b.get("name").and_then(Value::as_str).filter(|s| !s.is_empty())?;
            let input = b.get("input");
            let text = |key: &str| input.and_then(|i| i.get(key)).and_then(Value::as_str).filter(|s| !s.trim().is_empty());
            let file = if matches!(tool, "Edit" | "Write" | "MultiEdit" | "NotebookEdit") { text("file_path").or_else(|| text("notebook_path")) } else { None };
            let said = text("description").or_else(|| text("command")).or_else(|| text("file_path")).or_else(|| text("pattern")).or_else(|| text("url")).or_else(|| text("query"));
            Some(ToolUse { tool: clip(&plain(tool), 64), summary: said.map(|s| clip(&plain(s), SUMMARY_BYTES)), file: file.map(|f| clip(&plain(f), 512)) })
        })
        .collect();
    if uses.is_empty() { Incoming::Other } else { Incoming::ToolUses(uses) }
}

pub fn classify(line: &str) -> Incoming {
    let value: Value = match serde_json::from_str(line) {
        Ok(v) => v,
        Err(e) => return Incoming::Unreadable { why: format!("not JSON: {e}") },
    };
    let Some(object) = value.as_object() else {
        return Incoming::Unreadable { why: "not a JSON object".to_string() };
    };
    let kind = object.get("type").and_then(Value::as_str).unwrap_or("");
    match kind {
        "system" => match (object.get("subtype").and_then(Value::as_str), object.get("session_id").and_then(Value::as_str)) {
            (Some("init"), Some(id)) if !id.is_empty() => Incoming::Init { session_id: id.to_string() },
            _ => Incoming::Other,
        },
        "stream_event" => text_of(&value).map_or(Incoming::Other, Incoming::Text),
        "assistant" => tool_uses_of(&value),
        "result" => result_of(&value),
        "control_request" => request_of(&value),
        "control_response" => response_of(&value),
        "control_cancel_request" => match object.get("request_id").and_then(Value::as_str).filter(|s| !s.is_empty()) {
            Some(id) => Incoming::CancelRequest { request_id: id.to_string() },
            None => Incoming::Other,
        },
        _ => Incoming::Other,
    }
}

/// The text of a `text_delta` of the main agent. A subagent's words carry the id of the tool call that started it;
/// they are not the session's.
fn text_of(value: &Value) -> Option<String> {
    let event = value.get("event")?;
    if event.get("type")?.as_str()? != "content_block_delta" {
        return None;
    }
    let delta = event.get("delta")?;
    if delta.get("type")?.as_str()? != "text_delta" {
        return None;
    }
    if !matches!(value.get("parent_tool_use_id"), None | Some(Value::Null)) {
        return None;
    }
    let text = delta.get("text")?.as_str()?;
    (!text.is_empty()).then(|| text.to_string())
}

fn result_of(value: &Value) -> Incoming {
    let usage = crate::supervisor::usage::usage_of(value);
    if value.get("is_error").and_then(Value::as_bool) != Some(true) {
        return Incoming::Result { ok: true, reason: None, usage };
    }
    let subtype = value.get("subtype").and_then(Value::as_str).filter(|s| !s.is_empty() && *s != "success");
    let terminal = value.get("terminal_reason").and_then(Value::as_str).filter(|s| !s.is_empty() && *s != "completed");
    let said = value.get("result").and_then(Value::as_str).filter(|s| !s.trim().is_empty());
    let head = match (subtype, terminal) {
        (Some(s), Some(t)) => format!("{s} ({t})"),
        (Some(s), None) => s.to_string(),
        (None, Some(t)) => t.to_string(),
        (None, None) => String::new(),
    };
    let reason = match (head.is_empty(), said) {
        (false, Some(text)) => format!("{head}: {text}"),
        (false, None) => head,
        (true, Some(text)) => text.to_string(),
        (true, None) => "the turn failed".to_string(),
    };
    Incoming::Result { ok: false, reason: Some(clip(&plain(&reason), MAX_REASON_BYTES)), usage }
}

fn request_of(value: &Value) -> Incoming {
    let id = value.get("request_id").and_then(Value::as_str).filter(|s| !s.is_empty());
    let request = value.get("request");
    let subtype = request.and_then(|r| r.get("subtype")).and_then(Value::as_str).unwrap_or("");
    let Some(id) = id else {
        return Incoming::UnanswerableRequest { why: "a request of the CLI has no id, so it cannot be answered".to_string() };
    };
    if subtype != "can_use_tool" {
        return Incoming::UnknownRequest { request_id: id.to_string(), subtype: subtype.to_string() };
    }
    let tool = request.and_then(|r| r.get("tool_name")).and_then(Value::as_str).filter(|s| !s.is_empty());
    let Some(tool) = tool else {
        // it has an id and waits for an answer: refuse it by name, as any request this host does not handle
        return Incoming::UnknownRequest { request_id: id.to_string(), subtype: "can_use_tool with no tool name".to_string() };
    };
    // handed back when the tool is allowed, where the CLI wants an object: a request that carried none gets an empty one
    let input = request.and_then(|r| r.get("input")).cloned().unwrap_or_else(|| Value::Object(Default::default()));
    Incoming::PermissionRequest { request_id: id.to_string(), tool: tool.to_string(), input }
}

fn response_of(value: &Value) -> Incoming {
    let Some(response) = value.get("response") else { return Incoming::Other };
    let Some(id) = response.get("request_id").and_then(Value::as_str).filter(|s| !s.is_empty()) else { return Incoming::Other };
    let ok = response.get("subtype").and_then(Value::as_str) == Some("success");
    let error = if ok { None } else { Some(clip(&plain(response.get("error").and_then(Value::as_str).unwrap_or("the CLI refused the request")), MAX_REASON_BYTES)) };
    Incoming::ControlResponse { request_id: id.to_string(), ok, error }
}

/// Text the CLI or a program wrote, made safe to keep in the log and show: the escape sequences a terminal program writes for
/// colour and cursor movement are removed (left in, one abuts the word after it and hides a key from `redact`), any other control
/// character (a bare escape, a backspace, a bell) becomes the replacement character, a line break and a tab stay, and what looks
/// like a secret is masked (`redact`). The words of the agent itself are not passed through this: the log keeps what the agent says.
pub fn plain(text: &str) -> String {
    let controls: String = strip_escape_sequences(text).chars().map(|c| if c.is_control() && c != '\n' && c != '\t' { '\u{fffd}' } else { c }).collect();
    redact(&controls)
}

/// Removes `ESC [ parameters final-byte`, the sequence a terminal program writes for colour and cursor movement.
fn strip_escape_sequences(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' && chars.peek() == Some(&'[') {
            chars.next();
            while matches!(chars.peek(), Some(p) if ('\u{20}'..='\u{3f}').contains(p)) {
                chars.next();
            }
            if matches!(chars.peek(), Some(f) if ('\u{40}'..='\u{7e}').contains(f)) {
                chars.next();
            }
        } else {
            out.push(c);
        }
    }
    out
}

const MASK: &str = "[redacted]";
/// Keys and tokens that can be told by how they begin.
const SECRET_PREFIXES: [&str; 10] = ["sk-", "ghp_", "gho_", "ghs_", "ghu_", "github_pat_", "xoxb-", "xoxp-", "xapp-", "AKIA"];
/// Parts of a variable's name (split at underscores) that say it holds a secret.
const SECRET_NAME_PARTS: [&str; 6] = ["KEY", "TOKEN", "SECRET", "PASSWORD", "PASSWD", "CREDENTIALS"];
/// What a part of a name can end with, when the words of a name are written together (`AUTHTOKEN`, `CLIENTSECRET`, `APIKEY`):
/// `key` alone is not here, since a word that ends with it (`monkey`, `turkey`) is not a secret's name.
const SECRET_NAME_ENDS: [&str; 9] = ["TOKEN", "SECRET", "PASSWORD", "PASSWD", "PASSPHRASE", "APIKEY", "SECRETKEY", "ACCESSKEY", "PRIVATEKEY"];

/// Whether a part of a name says it holds a secret, after a number at its end and a plural `s` are put aside.
fn part_says_secret(part: &str) -> bool {
    let upper = part.trim_end_matches(|c: char| c.is_ascii_digit()).to_uppercase();
    let singular = upper.strip_suffix('S').unwrap_or(&upper);
    [upper.as_str(), singular].iter().any(|p| SECRET_NAME_PARTS.contains(p) || SECRET_NAME_ENDS.iter().any(|e| p.ends_with(e)))
}

/// Whether a name says it holds a secret: one of its parts is `key`, `token`, `secret`, `password` and the like. Parts are
/// split at underscores, at hyphens, where a lower-case letter meets an upper-case one and where a run of capitals ends before
/// a capital that begins a word, so `API_KEY`, `x-api-key`, `apiKey`, `APIKey`, `JWTSecret` and `--api-key` all say so; a
/// part is also read with a number or a plural `s` at its end (`TOKENS`, `PASSWORD1`) and when its words are written together
/// (`AUTHTOKEN`, `APIKEY`). A leading `--` of a flag is not a part.
fn is_secret_name(name: &str) -> bool {
    let chars: Vec<char> = name.trim_start_matches('-').chars().collect();
    let mut parts: Vec<String> = Vec::new();
    let mut part = String::new();
    for (i, &c) in chars.iter().enumerate() {
        if c == '_' || c == '-' {
            parts.push(std::mem::take(&mut part));
            continue;
        }
        let after_lower = i > 0 && chars[i - 1].is_lowercase();
        let ends_a_run = i > 0 && chars[i - 1].is_uppercase() && chars.get(i + 1).is_some_and(|n| n.is_lowercase());
        if c.is_uppercase() && (after_lower || ends_a_run) {
            parts.push(std::mem::take(&mut part));
        }
        part.push(c);
    }
    parts.push(part);
    parts.iter().any(|p| part_says_secret(p))
}

/// The text without its first, partial word: for text that begins where it was cut and not where it began. What is at the cut
/// can be the tail of a key whose prefix was cut away, which no match can recognise, so it is not shown; it is the one place
/// where a secret can be left in part, and dropping the word is what closes it. A text with no gap in it is dropped whole.
pub fn drop_partial_start(text: &str) -> &str {
    match text.find(char::is_whitespace) {
        Some(at) => text[at..].trim_start(),
        None => "",
    }
}

fn has_secret_prefix(value: &str) -> bool {
    SECRET_PREFIXES.iter().any(|p| value.starts_with(p) && value.len() >= p.len() + 16)
}

/// What the word after the one just read is to the masking.
#[derive(PartialEq)]
enum Next {
    Nothing,
    /// After `Bearer`: the next word is a credential.
    Bearer,
    /// After a secret's name and its `=` or `:`: the next word is its value, whatever it looks like and however it is quoted.
    Value,
    /// After a word that is a secret's name: a lone `=` or `:` that follows makes the word after that its value.
    Separator,
}

/// Masks what looks like a secret in text that is about to be kept: a key or token that begins like one (`sk-…`, which
/// is also Anthropic's `sk-ant-…`, `ghp_…`, `AKIA…`), the value of a secret's name in the forms `NAME=value`, `NAME="value"`, `NAME = value` and
/// `"name": "value"`, and the word that follows `Bearer`. It is a list of shapes and not a promise: a secret of another shape
/// is kept, and so are paths. It errs towards masking: the word after `key:` in a sentence goes too.
pub fn redact(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut word = String::new();
    let mut next = Next::Nothing;
    for c in text.chars() {
        let in_word = !(c.is_whitespace() || matches!(c, '"' | '\'' | ',' | ';' | '(' | ')' | '[' | ']' | '{' | '}' | '<' | '>' | '`'));
        if in_word {
            word.push(c);
        } else {
            out.push_str(&mask_word(&word, &mut next));
            word.clear();
            out.push(c);
        }
    }
    out.push_str(&mask_word(&word, &mut next));
    out
}

fn mask_word(word: &str, next: &mut Next) -> String {
    if word.is_empty() {
        return String::new();
    }
    match *next {
        Next::Bearer | Next::Value => {
            *next = Next::Nothing;
            return MASK.to_string();
        }
        Next::Separator => {
            if word == "=" || word == ":" {
                *next = Next::Value;
                return word.to_string();
            }
            *next = Next::Nothing;
        }
        Next::Nothing => {}
    }
    if word.eq_ignore_ascii_case("bearer") {
        *next = Next::Bearer;
        return word.to_string();
    }
    if let Some((name, value)) = word.split_once('=') {
        if is_secret_name(name) {
            if value.is_empty() {
                // `NAME="value"` and `NAME= value`: the value is the next word
                *next = Next::Value;
                return word.to_string();
            }
            return format!("{name}={MASK}");
        }
    }
    if let Some(stem) = word.strip_suffix(':') {
        if is_secret_name(stem) {
            *next = Next::Value;
            return word.to_string();
        }
    }
    let value = word.rsplit(['=', ':']).next().unwrap_or(word);
    if has_secret_prefix(value) {
        return format!("{}{MASK}", &word[..word.len() - value.len()]);
    }
    if word.starts_with("--") && is_secret_name(word) {
        // a flag that names a secret takes it as the next word: `--api-key sk-…`
        *next = Next::Value;
        return word.to_string();
    }
    if is_secret_name(word) {
        *next = Next::Separator;
    }
    word.to_string()
}

/// At most the last `max` bytes, cut on a character boundary: for text whose end is what matters.
pub fn clip_end(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_string();
    }
    let mut start = text.len() - max;
    while !text.is_char_boundary(start) {
        start += 1;
    }
    text[start..].to_string()
}

/// At most `max` bytes, cut on a character boundary.
pub fn clip(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.to_string();
    }
    let mut end = max;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text[..end].to_string()
}
