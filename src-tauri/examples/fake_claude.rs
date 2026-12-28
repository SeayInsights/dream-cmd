//! A stand-in for `claude -p --input-format stream-json --output-format stream-json`, for the backend's tests (ADR 0018).
//!
//! It speaks the lines the real CLI 2.1.330 printed (see `tests/fixtures/claude/`), and does what the probes of
//! work order 5180c9e9 saw the real one do: a turn begins with its own `system` `init`; `--resume` of a session with no
//! history prints a failed `result`, says so on stderr and exits 1; an interrupt aborts the turn and the process goes on;
//! with `--permission-prompt-tool stdio` a tool asks over the stream and waits, and without it nothing is asked.
//! What it does is chosen by the first word of the user message, so that a test reads as a story.
//!
//! This is a test double, not a claim about the CLI: `tests/claude_real.rs` is what runs the real one.

use std::io::{BufRead, Write};
use std::sync::mpsc;
use std::time::Duration;

use serde_json::{json, Value};

fn emit(line: &Value) {
    let out = std::io::stdout();
    let mut out = out.lock();
    let _ = writeln!(out, "{line}");
    let _ = out.flush();
}

fn emit_raw(text: &str) {
    let out = std::io::stdout();
    let mut out = out.lock();
    let _ = writeln!(out, "{text}");
    let _ = out.flush();
}

fn delta(session: &str, text: &str) -> Value {
    json!({"type":"stream_event","event":{"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":text}},"session_id":session,"parent_tool_use_id":null})
}

fn ok_result(session: &str, text: &str) -> Value {
    json!({"type":"result","subtype":"success","is_error":false,"result":text,"session_id":session,"terminal_reason":"completed"})
}

fn aborted_result(session: &str) -> Value {
    json!({"type":"result","subtype":"error_during_execution","is_error":true,"result":null,"session_id":session,"terminal_reason":"aborted_streaming"})
}

fn sleep_forever() -> ! {
    loop {
        std::thread::sleep(Duration::from_secs(3600));
    }
}

/// The lines of stdin, handed over one at a time and only when asked for, so that a turn that does not ask leaves the
/// pipe unread (the way a hung CLI does) and the writer fills it.
struct Input {
    permit: mpsc::Sender<()>,
    lines: mpsc::Receiver<Option<Value>>,
}

impl Input {
    fn new() -> Input {
        let (permit, wanted) = mpsc::channel::<()>();
        let (send, lines) = mpsc::channel::<Option<Value>>();
        std::thread::spawn(move || {
            let stdin = std::io::stdin();
            let mut stdin = stdin.lock();
            while wanted.recv().is_ok() {
                let mut line = String::new();
                match stdin.read_line(&mut line) {
                    Ok(0) | Err(_) => {
                        let _ = send.send(None);
                        return;
                    }
                    Ok(_) => {
                        let value = serde_json::from_str::<Value>(line.trim()).unwrap_or(Value::Null);
                        let _ = send.send(Some(value));
                    }
                }
            }
        });
        Input { permit, lines }
    }

    /// The next line, or None when stdin has been closed.
    fn next(&self) -> Option<Value> {
        let _ = self.permit.send(());
        self.lines.recv().ok().flatten()
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--sleep-forever") {
        sleep_forever();
    }
    // `--mark-after <seconds> <file>`: writes the file once the time has passed, if this process is still alive by then, so a test can
    // tell whether what the CLI left running was ended
    if args.first().map(String::as_str) == Some("--mark-after") {
        std::thread::sleep(Duration::from_secs(args.get(1).and_then(|s| s.parse().ok()).unwrap_or(1)));
        if let Some(file) = args.get(2) {
            let _ = std::fs::write(file, "still running");
        }
        return;
    }
    let value_of = |flag: &str| args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).cloned();
    let resume = value_of("--resume");
    let session = resume.clone().or_else(|| value_of("--session-id")).unwrap_or_else(|| "00000000-0000-4000-8000-000000000000".to_string());
    let asks_host = args.iter().any(|a| a == "--permission-prompt-tool");
    // what the stand-in remembers lives in the session's own folder, so that tests running side by side do not share it:
    // `.fake-claude/<session id>` is the transcript a turn leaves, and `.fake-claude-resume-broken` makes a resume fail
    // for a reason other than a missing history
    let cwd = std::env::current_dir().unwrap();
    let store = cwd.join(".fake-claude");
    let transcript = store.join(&session);
    // every start leaves its arguments, one line each, so that a test can see what the question whether a session can be
    // resumed was asked with, and not only the process that went on
    if std::fs::create_dir_all(&store).is_ok() {
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(store.join("starts.log")) {
            let _ = writeln!(f, "{}", args.join(" "));
        }
    }

    // and the same arguments as a list, one JSON array a line, so that a text with spaces, new lines or quotes in it is seen as the one
    // argument it is, and a text cut or split on the way is seen too (the line above cannot tell)
    if store.is_dir() {
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(store.join("starts-argv.log")) {
            let _ = writeln!(f, "{}", serde_json::to_string(&args).unwrap_or_default());
        }
    }

    // and the environment each start had (the CLAUDE and ANTHROPIC variables with their values, PATH, and every variable), so that the environment of the question whether a session can be
    // resumed is seen as well as that of the process that went on
    if store.is_dir() {
        // the CLAUDE and ANTHROPIC variables with their values, PATH, and then every variable there is: a start whose
        // owner configuration was blanked, changed or dropped is seen as well as one that kept a marker
        let mut seen: Vec<String> = std::env::vars_os()
            .map(|(k, v)| (k.to_string_lossy().to_string(), v.to_string_lossy().to_string()))
            .filter(|(k, _)| k.to_uppercase().starts_with("CLAUDE") || k.to_uppercase().starts_with("ANTHROPIC"))
            .map(|(k, v)| format!("{k}={v}"))
            .collect();
        seen.sort();
        seen.push(format!("PATH={}", std::env::var_os("PATH").map(|v| v.to_string_lossy().to_string()).unwrap_or_default()));
        // and the whole environment, every name with its value, so that a start that lost HOME, SystemRoot or a proxy setting is seen too
        let mut all: Vec<(String, String)> = std::env::vars_os().map(|(k, v)| (k.to_string_lossy().to_string(), v.to_string_lossy().to_string())).collect();
        all.sort();
        seen.push(format!("ALL={all:?}"));
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(store.join("starts-env.log")) {
            let _ = writeln!(f, "{}", seen.join("|"));
        }
    }

    if resume.is_some() && cwd.join(".fake-claude-resume-hang").exists() {
        // never answers the question whether the session can be resumed
        sleep_forever();
    }
    if resume.is_some() && cwd.join(".fake-claude-resume-broken").exists() {
        emit(&json!({"type":"result","subtype":"error_during_execution","duration_ms":0,"is_error":true,"num_turns":0,"session_id":session,"padding":"x".repeat(900)}));
        eprintln!("authentication failed: please log in again");
        std::process::exit(1);
    }
    if resume.is_some() && cwd.join(".fake-claude-resume-linger").exists() && !transcript.exists() {
        // says there is no history, and leaves something running that holds the output
        let me = std::env::current_exe().unwrap();
        let woke = cwd.join(".fake-claude-linger-woke");
        let child = std::process::Command::new(me).arg("--mark-after").arg("4").arg(&woke).stdin(std::process::Stdio::null()).spawn().unwrap();
        std::mem::forget(child);
    }
    if resume.is_some() && !transcript.exists() {
        eprintln!("No conversation found with session ID: {session}");
        emit(&json!({"type":"result","subtype":"error_during_execution","is_error":true,"num_turns":0,"session_id":session}));
        std::process::exit(1);
    }

    let input = Input::new();
    let mut turns = 0u32;
    let mut requests = 0u32;
    while let Some(line) = input.next() {
        let kind = line["type"].as_str().unwrap_or("");
        if kind == "control_request" {
            // an interrupt with no turn running
            let id = line["request_id"].as_str().unwrap_or("");
            emit(&json!({"type":"control_response","response":{"subtype":"success","request_id":id,"response":{"still_queued":[]}}}));
            continue;
        }
        if kind != "user" {
            continue;
        }
        let content = line["message"]["content"].as_str().unwrap_or("").to_string();
        turns += 1;
        let _ = std::fs::create_dir_all(&store);
        let _ = std::fs::write(&transcript, format!("{turns}"));
        emit(&json!({"type":"system","subtype":"init","session_id":session}));
        let mut words = content.split_whitespace();
        let command = words.next().unwrap_or("");
        let rest: Vec<&str> = words.collect();
        match command {
            "say" => {
                for w in &rest {
                    emit(&delta(&session, &format!("{w} ")));
                }
                emit(&ok_result(&session, &rest.join(" ")));
            }
            "flood" => {
                let n: usize = rest.first().and_then(|s| s.parse().ok()).unwrap_or(100);
                for i in 0..n {
                    emit(&delta(&session, &format!("w{i} ")));
                }
                emit(&ok_result(&session, "flooded"));
            }
            "ask" | "say-then-ask" => {
                let tool = rest.first().copied().unwrap_or("Bash");
                if command == "say-then-ask" {
                    // two deltas in a row, so the second is held by the host's batching when the request follows
                    emit(&delta(&session, "first "));
                    emit(&delta(&session, "second "));
                }
                if !asks_host {
                    emit(&delta(&session, "auto-denied"));
                    emit(&ok_result(&session, "auto-denied"));
                } else {
                    requests += 1;
                    let id = format!("fake-req-{requests}");
                    emit(&json!({"type":"control_request","request_id":id,"request":{"subtype":"can_use_tool","tool_name":tool,"input":{"command":"echo hi"}}}));
                    // wait for the answer; a request of the host (an interrupt) is answered too
                    loop {
                        let Some(answer) = input.next() else { std::process::exit(0) };
                        if answer["type"] == "control_request" && answer["request"]["subtype"] == "interrupt" {
                            let int_id = answer["request_id"].as_str().unwrap_or("");
                            emit(&json!({"type":"control_cancel_request","request_id":format!("fake-req-{requests}")}));
                            emit(&json!({"type":"control_response","response":{"subtype":"success","request_id":int_id,"response":{"still_queued":[]}}}));
                            emit(&json!({"type":"result","subtype":"error_during_execution","is_error":true,"result":"","session_id":session,"terminal_reason":"aborted_tools"}));
                            break;
                        }
                        if answer["type"] == "control_response" && answer["response"]["request_id"] == json!(id) {
                            let behavior = answer["response"]["response"]["behavior"].as_str().unwrap_or("?").to_string();
                            if behavior == "allow" {
                                let echoed = answer["response"]["response"]["updatedInput"]["command"].as_str().unwrap_or("none").to_string();
                                emit(&delta(&session, &format!("ran {tool} input={echoed}")));
                            } else {
                                let why = answer["response"]["response"]["message"].as_str().unwrap_or("").to_string();
                                emit(&delta(&session, &format!("refused {tool}: {why}")));
                            }
                            emit(&ok_result(&session, &behavior));
                            break;
                        }
                    }
                }
            }
            "unknown-request" => {
                emit(&json!({"type":"control_request","request_id":"fake-u1","request":{"subtype":"hook_callback","callback_id":"x"}}));
                loop {
                    let Some(answer) = input.next() else { std::process::exit(0) };
                    if answer["type"] == "control_response" && answer["response"]["request_id"] == json!("fake-u1") {
                        let subtype = answer["response"]["subtype"].as_str().unwrap_or("?").to_string();
                        emit(&delta(&session, &format!("answered:{subtype}")));
                        emit(&ok_result(&session, "answered"));
                        break;
                    }
                }
            }
            "hang" | "hang2" => {
                if command == "hang2" {
                    emit(&delta(&session, "one "));
                    emit(&delta(&session, "two "));
                } else {
                    emit(&delta(&session, "working "));
                }
                // the turn goes on until an interrupt arrives; other lines are queued and ignored
                loop {
                    let Some(next) = input.next() else { std::process::exit(0) };
                    if next["type"] == "control_request" && next["request"]["subtype"] == "interrupt" {
                        let id = next["request_id"].as_str().unwrap_or("");
                        emit(&json!({"type":"control_response","response":{"subtype":"success","request_id":id,"response":{"still_queued":[]}}}));
                        emit(&aborted_result(&session));
                        break;
                    }
                }
            }
            "hang-refuse" => {
                // the turn goes on, and an interrupt is refused: the CLI answers it with an error and the turn is not aborted
                emit(&delta(&session, "working "));
                loop {
                    let Some(next) = input.next() else { std::process::exit(0) };
                    if next["type"] == "control_request" && next["request"]["subtype"] == "interrupt" {
                        let id = next["request_id"].as_str().unwrap_or("");
                        emit(&json!({"type":"control_response","response":{"subtype":"error","request_id":id,"error":"no turn can be interrupted now (stand-in)"}}));
                        sleep_forever();
                    }
                }
            }
            "slowread" => {
                // the turn ends, and the next line is read only after seven seconds: a write waits that long, and goes through
                emit(&delta(&session, "slow "));
                emit(&ok_result(&session, "slow"));
                std::thread::sleep(Duration::from_secs(7));
            }
            "stuck" => {
                // the turn ends, and then nothing more is ever read: the pipe fills and a writer blocks
                emit(&delta(&session, "stuck "));
                emit(&ok_result(&session, "stuck"));
                sleep_forever();
            }
            "ask2" => {
                // two requests at once, which the real CLI was not seen to do; both are waited on, answered in the order they were made
                let ids: Vec<String> = (0..2).map(|_| { requests += 1; format!("fake-req-{requests}") }).collect();
                for id in &ids {
                    emit(&json!({"type":"control_request","request_id":id,"request":{"subtype":"can_use_tool","tool_name":"Bash","input":{"command":format!("echo {id}")}}}));
                }
                let mut answered = Vec::new();
                while answered.len() < 2 {
                    let Some(answer) = input.next() else { std::process::exit(0) };
                    if answer["type"] == "control_response" {
                        let id = answer["response"]["request_id"].as_str().unwrap_or("").to_string();
                        let echoed = answer["response"]["response"]["updatedInput"]["command"].as_str().unwrap_or("none").to_string();
                        answered.push(format!("{id}={echoed}"));
                    }
                }
                emit(&delta(&session, &answered.join(" ")));
                emit(&ok_result(&session, "ask2"));
            }
            "ask2-cancel-first" => {
                // two requests at once; on an interrupt the first is withdrawn and the second goes on waiting for its answer
                let ids: Vec<String> = (0..2).map(|_| { requests += 1; format!("fake-req-{requests}") }).collect();
                for id in &ids {
                    emit(&json!({"type":"control_request","request_id":id,"request":{"subtype":"can_use_tool","tool_name":"Bash","input":{"command":format!("echo {id}")}}}));
                }
                loop {
                    let Some(next) = input.next() else { std::process::exit(0) };
                    if next["type"] == "control_request" && next["request"]["subtype"] == "interrupt" {
                        let int_id = next["request_id"].as_str().unwrap_or("");
                        emit(&json!({"type":"control_cancel_request","request_id":ids[0]}));
                        emit(&json!({"type":"control_response","response":{"subtype":"success","request_id":int_id,"response":{"still_queued":[]}}}));
                        break;
                    }
                }
                loop {
                    let Some(answer) = input.next() else { std::process::exit(0) };
                    if answer["type"] == "control_response" && answer["response"]["request_id"] == json!(ids[1]) {
                        let echoed = answer["response"]["response"]["updatedInput"]["command"].as_str().unwrap_or("none").to_string();
                        emit(&delta(&session, &format!("{}={echoed}", ids[1])));
                        emit(&ok_result(&session, "ask2-cancel-first"));
                        break;
                    }
                }
            }
            "ask-exit" => {
                // a request is put, and the process ends before it is answered
                requests += 1;
                let id = format!("fake-req-{requests}");
                emit(&json!({"type":"control_request","request_id":id,"request":{"subtype":"can_use_tool","tool_name":"Bash","input":{"command":"echo hi"}}}));
                std::thread::sleep(Duration::from_millis(500));
                std::process::exit(3);
            }
            "ask-abort" => {
                // the turn ends with a request outstanding and no withdrawal of it
                requests += 1;
                let id = format!("fake-req-{requests}");
                emit(&json!({"type":"control_request","request_id":id,"request":{"subtype":"can_use_tool","tool_name":"Bash","input":{"command":"echo hi"}}}));
                emit(&aborted_result(&session));
            }
            "bad-no-tool" => {
                // a request to use a tool that names none, with an id: the CLI waits for an answer
                emit(&json!({"type":"control_request","request_id":"fake-bad-1","request":{"subtype":"can_use_tool","input":{}}}));
                loop {
                    let Some(answer) = input.next() else { std::process::exit(0) };
                    if answer["type"] == "control_response" && answer["response"]["request_id"] == json!("fake-bad-1") {
                        emit(&delta(&session, &format!("refused:{}", answer["response"]["subtype"].as_str().unwrap_or("?"))));
                        emit(&ok_result(&session, "bad-no-tool"));
                        break;
                    }
                }
            }
            "bad-no-id" => {
                // a request with no id, which nothing can be answered to
                emit(&json!({"type":"control_request","request":{"subtype":"can_use_tool","tool_name":"Bash","input":{}}}));
                sleep_forever();
            }
            "ask-text-ask" => {
                // a request, words with no withdrawal line, and a second request: the log reads the words as a withdrawal
                requests += 1;
                let first = format!("fake-req-{requests}");
                emit(&json!({"type":"control_request","request_id":first,"request":{"subtype":"can_use_tool","tool_name":"Bash","input":{"command":"echo one"}}}));
                std::thread::sleep(Duration::from_millis(300));
                emit(&delta(&session, "moved on "));
                requests += 1;
                let second = format!("fake-req-{requests}");
                emit(&json!({"type":"control_request","request_id":second,"request":{"subtype":"can_use_tool","tool_name":"Bash","input":{"command":"echo two"}}}));
                loop {
                    let Some(answer) = input.next() else { std::process::exit(0) };
                    if answer["type"] == "control_response" && answer["response"]["request_id"] == json!(second) {
                        emit(&delta(&session, "second answered"));
                        emit(&ok_result(&session, "ask-text-ask"));
                        break;
                    }
                }
            }
            "ask-withdraw-continue" => {
                // the request is withdrawn and the turn carries on: not seen from the real CLI
                requests += 1;
                let id = format!("fake-req-{requests}");
                emit(&json!({"type":"control_request","request_id":id,"request":{"subtype":"can_use_tool","tool_name":"Bash","input":{"command":"echo hi"}}}));
                std::thread::sleep(Duration::from_millis(300));
                emit(&json!({"type":"control_cancel_request","request_id":id}));
                emit(&delta(&session, "carried on"));
                emit(&ok_result(&session, "carried on"));
            }
            "ask-cancel" => {
                // the request is withdrawn on an interrupt, and the turn ends only three seconds later
                requests += 1;
                let id = format!("fake-req-{requests}");
                emit(&json!({"type":"control_request","request_id":id,"request":{"subtype":"can_use_tool","tool_name":"Bash","input":{"command":"echo hi"}}}));
                loop {
                    let Some(next) = input.next() else { std::process::exit(0) };
                    if next["type"] == "control_request" && next["request"]["subtype"] == "interrupt" {
                        let int_id = next["request_id"].as_str().unwrap_or("");
                        emit(&json!({"type":"control_cancel_request","request_id":id}));
                        emit(&json!({"type":"control_response","response":{"subtype":"success","request_id":int_id,"response":{"still_queued":[]}}}));
                        std::thread::sleep(Duration::from_secs(3));
                        emit(&aborted_result(&session));
                        break;
                    }
                }
            }
            "two-then-huge" => {
                emit(&delta(&session, "one "));
                emit(&delta(&session, "two "));
                let out = std::io::stdout();
                let mut out = out.lock();
                let chunk = vec![b'x'; 1024 * 1024];
                for _ in 0..17 {
                    let _ = out.write_all(&chunk);
                }
                let _ = out.write_all(b"\n");
                let _ = out.flush();
            }
            "noisy-crash" => {
                for n in 0..400 {
                    eprintln!("startup noise line {n:04} to fill the buffer well past the part that is kept");
                }
                eprintln!("\u{1b}[31mFINAL-LINE: the reason the CLI died\u{1b}[0m");
                std::process::exit(3);
            }
            "numbered-stderr" => {
                // 900 words of 6 bytes each, numbered, so that a test can tell which bytes of stderr the reason keeps
                for n in 1..=900 {
                    eprint!("w{n:04} ");
                }
                std::process::exit(3);
            }
            "key-at-the-window-start" => {
                // a key that begins before the oldest byte of what is held of stderr, with colour codes after it that shrink the text
                // below what is shown: 67 of its characters are what the held window starts with
                eprintln!("sk-ant-api03-{}", "A".repeat(83));
                eprint!("{}", "\u{1b}[0m".repeat(985));
                eprintln!("END");
                std::process::exit(3);
            }
            "word-at-the-cut" => {
                // one word of 3700 characters and then a short one, in less than is held: the cut to the last 3500 bytes falls inside
                // the long word, so what is shown would begin with a part of it
                eprintln!("{} END", "b".repeat(3700));
                std::process::exit(3);
            }
            "key-at-the-cut" => {
                // a key that begins 3540 bytes from the end of stderr: a cut to the last 3500 bytes made before the masking leaves
                // 56 of its characters, without the prefix that says what it is
                eprintln!("sk-ant-api03-{}", "A".repeat(83));
                eprintln!("{}", "f".repeat(3442));
                std::process::exit(3);
            }
            "secret-crash" => {
                eprintln!("startup: ANTHROPIC_API_KEY=sk-ant-api03-ABCDEFGHIJKLMNOP1234");
                eprintln!("request failed: Authorization: Bearer abc.def.ghi-secret-bearer");
                eprintln!("FINAL-LINE: the reason the CLI died");
                std::process::exit(3);
            }
            "coloured-crash" => {
                // an escape sequence every few bytes, so that once each is three bytes of replacement text the tail is far over 4096
                let style = "\u{1b}[0m".repeat(30);
                for n in 0..300 {
                    eprintln!("{style}startup line {n:04}{style} with colour, as a terminal program writes it");
                }
                eprintln!("{style}FINAL-LINE: the reason the CLI died{style}");
                std::process::exit(3);
            }
            "two-then-crash" => {
                emit(&delta(&session, "one "));
                emit(&delta(&session, "two "));
                std::process::exit(3);
            }
            "unterminated" => {
                // a last line with no line ending, and then the end
                let out = std::io::stdout();
                let mut out = out.lock();
                let _ = write!(out, "{}", delta(&session, "tail-text"));
                let _ = out.flush();
                std::process::exit(0);
            }
            "stream-forever" => {
                let mut n = 0u64;
                loop {
                    emit(&delta(&session, &format!("w{n} ")));
                    n += 1;
                }
            }
            "close-output" => {
                // the output is closed and the process goes on: it can say nothing more and does not end
                #[cfg(windows)]
                {
                    use std::os::windows::io::AsRawHandle;
                    unsafe { windows_sys::Win32::Foundation::CloseHandle(std::io::stdout().as_raw_handle() as _) };
                }
                #[cfg(unix)]
                unsafe {
                    libc::close(1)
                };
                sleep_forever();
            }
            "crash" => {
                eprintln!("boom: something broke");
                std::process::exit(3);
            }
            "exit-clean" => std::process::exit(0),
            "spawn-child" => {
                let me = std::env::current_exe().unwrap();
                let child = std::process::Command::new(me).arg("--sleep-forever").stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).spawn().unwrap();
                emit(&delta(&session, &format!("child={} self={}", child.id(), std::process::id())));
                emit(&ok_result(&session, "spawned"));
                std::mem::forget(child);
            }
            "huge" => {
                let n: usize = rest.first().and_then(|s| s.parse().ok()).unwrap_or(1000);
                let out = std::io::stdout();
                let mut out = out.lock();
                let chunk = vec![b'x'; 1024 * 1024];
                let mut left = n;
                while left > 0 {
                    let k = left.min(chunk.len());
                    let _ = out.write_all(&chunk[..k]);
                    left -= k;
                }
                let _ = out.write_all(b"\n");
                let _ = out.flush();
            }
            "garbage" => {
                emit_raw("this is not json at all");
                emit_raw("{\"type\":\"future_kind_of_line\",\"x\":1}");
                emit(&delta(&session, "after-garbage"));
                emit(&ok_result(&session, "ok"));
            }
            "fail" => {
                emit(&json!({"type":"result","subtype":"success","is_error":true,"result":"API Error: 400 model_not_found","session_id":session,"terminal_reason":"completed"}));
            }
            "env" => {
                let mut names: Vec<String> = std::env::vars().map(|(k, _)| k).filter(|k| k.to_uppercase().starts_with("CLAUDE")).collect();
                names.sort();
                emit(&delta(&session, &format!("env:{}", names.join(","))));
                emit(&ok_result(&session, "env"));
            }
            "envraw" => {
                // a value as the process has it, whole, also when it is not text (Debug of an OsString escapes what is not)
                let name = rest.first().copied().unwrap_or("");
                let said = match std::env::var_os(name) {
                    Some(value) => format!("{name}={value:?}"),
                    None => format!("{name} is not set"),
                };
                emit(&delta(&session, &said));
                emit(&ok_result(&session, "envraw"));
            }
            "envvalue" => {
                // the value of one variable, as the process has it: the owner's configuration must arrive whole
                let name = rest.first().copied().unwrap_or("");
                let said = match std::env::var(name) {
                    Ok(value) => format!("{name}={value}"),
                    Err(_) => format!("{name} is not set"),
                };
                emit(&delta(&session, &said));
                emit(&ok_result(&session, "envvalue"));
            }
            "args" => {
                emit(&delta(&session, &format!("args:{}", args.join(" "))));
                emit(&ok_result(&session, "args"));
            }
            "cwd" => {
                emit(&delta(&session, &format!("cwd:{}", std::env::current_dir().unwrap().display())));
                emit(&ok_result(&session, "cwd"));
            }
            "pid" => {
                emit(&delta(&session, &format!("pid={}", std::process::id())));
                emit(&ok_result(&session, "pid"));
            }
            "length" => {
                emit(&delta(&session, &format!("length={}", content.len())));
                emit(&ok_result(&session, "length"));
            }
            _ => {
                emit(&delta(&session, &format!("echo:{content}")));
                emit(&ok_result(&session, &content));
            }
        }
    }
}
