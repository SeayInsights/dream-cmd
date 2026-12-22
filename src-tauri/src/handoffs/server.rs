//! The server the hand-off tools are reached through (ADR 0022): HTTP on `127.0.0.1`, one POST path, a token for each session.
//!
//! Hand-rolled over `std::net` on purpose: it serves one path, one method and `Connection: close`, and a larger HTTP stack
//! would be more code to trust than this. Every limit is a constant here. Who is calling is decided by the bearer token and by
//! nothing in the body: the token is minted for one session, names that session's agent, and is never written down.

use std::collections::HashMap;
use std::fmt;
use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

use super::mcp::{self, Answer, MAX_BODY};
use super::tools::{ConnectionSlot, GrantSlot, HandoffTools};

/// The environment variable a session's token travels in, to the CLI; the MCP configuration holds `${DREAM_COMMAND_HANDOFF_TOKEN}`.
pub const TOKEN_ENV: &str = "DREAM_COMMAND_HANDOFF_TOKEN";
/// The one path that is served.
pub const PATH: &str = "/mcp";
const MAX_HEADERS: usize = 16 * 1024;
const MAX_CONNECTIONS: usize = 32;
const DEFAULT_TIMEOUT: Duration = Duration::from_secs(10);

struct Grant {
    session_id: String,
    agent_id: String,
}

/// The tokens of the sessions that are agents. A token is 256 random bits in hex; only its hash is kept.
#[derive(Default)]
pub struct Tokens {
    by_hash: Mutex<HashMap<[u8; 32], Grant>>,
}

impl fmt::Debug for Tokens {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Tokens({} held)", self.len())
    }
}

fn hash(token: &str) -> [u8; 32] {
    Sha256::digest(token.as_bytes()).into()
}

impl Tokens {
    pub fn new() -> Tokens {
        Tokens::default()
    }

    /// A token for the session `session_id`, which runs the agent `agent_id`. A session has one: the one it had before stops working.
    pub fn mint(&self, session_id: &str, agent_id: &str) -> Result<String, String> {
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes).map_err(|e| format!("no random bytes for a token: {e}"))?;
        let token: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        let mut map = self.by_hash.lock().unwrap_or_else(|e| e.into_inner());
        map.retain(|_, g| g.session_id != session_id);
        map.insert(hash(&token), Grant { session_id: session_id.to_string(), agent_id: agent_id.to_string() });
        Ok(token)
    }

    /// The session ended: its token stops working.
    pub fn revoke(&self, session_id: &str) {
        self.by_hash.lock().unwrap_or_else(|e| e.into_inner()).retain(|_, g| g.session_id != session_id);
    }

    /// This token stops working, whichever session it was for. A process that ends revokes the token it was given, and not its
    /// session's: a session that has started again has a token of its own by then, which this must not take away.
    pub fn revoke_token(&self, token: &str) {
        self.by_hash.lock().unwrap_or_else(|e| e.into_inner()).remove(&hash(token));
    }

    /// The agent that a live session runs, if its token is still held: how the gate tells which agent is asking.
    pub fn agent_for_session(&self, session_id: &str) -> Option<String> {
        self.by_hash.lock().unwrap_or_else(|e| e.into_inner()).values().find(|g| g.session_id == session_id).map(|g| g.agent_id.clone())
    }

    /// The agent a token was minted for.
    pub fn agent_for(&self, token: &str) -> Option<String> {
        self.who_is(token).map(|(_, agent)| agent)
    }

    /// The session and the agent a token was minted for.
    pub fn who_is(&self, token: &str) -> Option<(String, String)> {
        self.by_hash.lock().unwrap_or_else(|e| e.into_inner()).get(&hash(token)).map(|g| (g.session_id.clone(), g.agent_id.clone()))
    }

    pub fn len(&self) -> usize {
        self.by_hash.lock().unwrap_or_else(|e| e.into_inner()).len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

pub struct HandoffServer {
    addr: SocketAddr,
    connections: ConnectionSlot,
    grants: GrantSlot,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl HandoffServer {
    /// Starts serving on a port the system picks, on the loopback address only.
    pub fn start(tools: Arc<HandoffTools>, tokens: Arc<Tokens>) -> io::Result<HandoffServer> {
        HandoffServer::start_with_timeout(tools, tokens, DEFAULT_TIMEOUT)
    }

    /// As `start`, with how long a connection may take to send its request.
    pub fn start_with_timeout(tools: Arc<HandoffTools>, tokens: Arc<Tokens>, timeout: Duration) -> io::Result<HandoffServer> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let addr = listener.local_addr()?;
        let stop = Arc::new(AtomicBool::new(false));
        let live = Arc::new(AtomicUsize::new(0));
        let connections: ConnectionSlot = Arc::new(RwLock::new(None));
        let slot = connections.clone();
        let grants: GrantSlot = Arc::new(RwLock::new(None));
        let grant_slot = grants.clone();
        let flag = stop.clone();
        listener.set_nonblocking(true)?;
        let thread = std::thread::Builder::new().name("handoff-server".to_string()).spawn(move || {
            // The listener does not block, so that `stop` ends this loop by the flag alone and never has to wake it with a connection.
            while !flag.load(Ordering::SeqCst) {
                let stream = match listener.accept() {
                    Ok((stream, _)) => stream,
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                        std::thread::sleep(Duration::from_millis(10));
                        continue;
                    }
                    Err(_) => {
                        std::thread::sleep(Duration::from_millis(10));
                        continue;
                    }
                };
                if stream.set_nonblocking(false).is_err() {
                    continue;
                }
                if live.fetch_add(1, Ordering::SeqCst) >= MAX_CONNECTIONS {
                    live.fetch_sub(1, Ordering::SeqCst);
                    drop(stream);
                    continue;
                }
                let (tools, tokens, count, connections, grants) = (tools.clone(), tokens.clone(), live.clone(), slot.clone(), grant_slot.clone());
                let spawned = std::thread::Builder::new().name("handoff-connection".to_string()).spawn(move || {
                    let _ = serve(stream, addr, &tools, &tokens, &connections, &grants, timeout);
                    count.fetch_sub(1, Ordering::SeqCst);
                });
                if spawned.is_err() {
                    // the closure was dropped without running, so the count it would have given back is given back here
                    live.fetch_sub(1, Ordering::SeqCst);
                }
            }
        })?;
        Ok(HandoffServer { addr, connections, grants, stop, thread: Some(thread) })
    }

    /// Where the owner's connections are put, once they are open; the tools of an agent's connections are served from then on.
    pub fn connections(&self) -> ConnectionSlot {
        self.connections.clone()
    }

    /// Where the approval gate's grants are put (ADR 0023 decision 11): until they are, no connection tool runs, whatever the token.
    pub fn grants(&self) -> GrantSlot {
        self.grants.clone()
    }

    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    pub fn port(&self) -> u16 {
        self.addr.port()
    }

    /// Where a session's CLI is told to find it.
    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}{PATH}", self.addr.port())
    }

    /// Stops accepting, and returns when the accepting thread has ended.
    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for HandoffServer {
    fn drop(&mut self) {
        self.stop();
    }
}

struct Reply {
    code: u16,
    reason: &'static str,
    body: String,
    extra: &'static str,
}

impl Reply {
    fn new(code: u16, reason: &'static str) -> Reply {
        Reply { code, reason, body: String::new(), extra: "" }
    }
    fn with_extra(mut self, extra: &'static str) -> Reply {
        self.extra = extra;
        self
    }
}

fn write_reply(stream: &mut TcpStream, r: &Reply) -> io::Result<()> {
    let head = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n{}\r\n",
        r.code,
        r.reason,
        r.body.len(),
        r.extra
    );
    stream.write_all(head.as_bytes())?;
    stream.write_all(r.body.as_bytes())?;
    stream.flush()
}

/// Lets the next read wait only for the time that is left of the whole request, so that a connection that sends a byte at a time
/// is cut at the limit and does not keep its place for as long as it keeps sending. False when no time is left.
fn arm(stream: &TcpStream, deadline: Instant) -> bool {
    let left = deadline.saturating_duration_since(Instant::now());
    !left.is_zero() && stream.set_read_timeout(Some(left)).is_ok()
}

/// Reads up to the blank line that ends the headers, and returns them and whatever of the body came with them.
fn read_head(stream: &mut TcpStream, deadline: Instant) -> Result<(String, Vec<u8>), Reply> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 2048];
    loop {
        if let Some(at) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            let rest = buf.split_off(at + 4);
            buf.truncate(at);
            return String::from_utf8(buf).map(|h| (h, rest)).map_err(|_| Reply::new(400, "Bad Request"));
        }
        if buf.len() > MAX_HEADERS {
            return Err(Reply::new(431, "Request Header Fields Too Large"));
        }
        if !arm(stream, deadline) {
            return Err(Reply::new(408, "Request Timeout"));
        }
        match stream.read(&mut chunk) {
            Ok(0) => return Err(Reply::new(400, "Bad Request")),
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
            Err(_) => return Err(Reply::new(408, "Request Timeout")),
        }
    }
}

fn serve(mut stream: TcpStream, addr: SocketAddr, tools: &HandoffTools, tokens: &Tokens, connections: &ConnectionSlot, grants: &GrantSlot, timeout: Duration) -> io::Result<()> {
    stream.set_write_timeout(Some(timeout))?;
    // the limit is for the whole request, head and body together
    let deadline = Instant::now() + timeout;
    let reply = respond(&mut stream, addr, tools, tokens, connections, grants, deadline);
    write_reply(&mut stream, &reply)
}

fn respond(stream: &mut TcpStream, addr: SocketAddr, tools: &HandoffTools, tokens: &Tokens, connections: &ConnectionSlot, grants: &GrantSlot, deadline: Instant) -> Reply {
    let (head, mut body) = match read_head(stream, deadline) {
        Ok(h) => h,
        Err(r) => return r,
    };
    let mut lines = head.split("\r\n");
    let request_line = lines.next().unwrap_or("");
    let mut parts = request_line.split(' ');
    let (method, path, version) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    if !version.starts_with("HTTP/1.") || parts.next().is_some() {
        return Reply::new(400, "Bad Request");
    }
    let mut headers: Vec<(String, String)> = Vec::new();
    for line in lines {
        let Some((name, value)) = line.split_once(':') else { return Reply::new(400, "Bad Request") };
        // a header's name is a token: no space, no control character, not empty
        if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b)) {
            return Reply::new(400, "Bad Request");
        }
        headers.push((name.trim().to_ascii_lowercase(), value.trim().to_string()));
    }
    let header = |name: &str| headers.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str());
    let count = |name: &str| headers.iter().filter(|(n, _)| n == name).count();

    // a request that is not for this server's one path and method, in the cheapest order
    if path != PATH {
        return Reply::new(404, "Not Found");
    }
    // a page in a browser cannot reach this: it names itself with an Origin the CLI never sends, and a rebinding page carries its own Host
    let host_ok = header("host").is_some_and(|h| h == format!("127.0.0.1:{}", addr.port()) || h == format!("localhost:{}", addr.port()));
    if !host_ok || header("origin").is_some() || count("host") != 1 {
        return Reply::new(403, "Forbidden");
    }
    if method != "POST" {
        return Reply::new(405, "Method Not Allowed").with_extra("Allow: POST\r\n");
    }
    let token = header("authorization").and_then(|v| v.strip_prefix("Bearer ")).map(str::trim);
    let Some((session, agent)) = token.and_then(|t| tokens.who_is(t)) else {
        return Reply::new(401, "Unauthorized").with_extra("WWW-Authenticate: Bearer\r\n");
    };
    if header("transfer-encoding").is_some() || count("content-length") > 1 {
        return Reply::new(501, "Not Implemented");
    }
    let Some(length) = header("content-length") else { return Reply::new(411, "Length Required") };
    let Ok(length) = length.parse::<usize>() else { return Reply::new(400, "Bad Request") };
    if length > MAX_BODY {
        return Reply::new(413, "Content Too Large");
    }
    while body.len() < length {
        let mut chunk = vec![0u8; (length - body.len()).min(16 * 1024)];
        if !arm(stream, deadline) {
            return Reply::new(408, "Request Timeout");
        }
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => return Reply::new(408, "Request Timeout"),
            Ok(n) => body.extend_from_slice(&chunk[..n]),
        }
    }
    body.truncate(length);
    let Ok(text) = String::from_utf8(body) else { return Reply::new(400, "Bad Request") };
    // the lock is not held over the call: a connection can take a minute to answer
    let gateway = connections.read().unwrap_or_else(|e| e.into_inner()).clone();
    // a connection's tool runs for a call the gate let through and uses up its grant; the token says who is calling, and is not that decision
    let grants = grants.read().unwrap_or_else(|e| e.into_inner()).clone();
    let permit = |tool: &str| grants.as_ref().is_some_and(|g| g.take(&session, tool));
    match mcp::handle_with_session(tools, gateway.as_deref(), &agent, Some(&session), &permit, &text) {
        Answer::Json(json) => Reply { code: 200, reason: "OK", body: json, extra: "" },
        Answer::Accepted => Reply::new(202, "Accepted"),
    }
}
