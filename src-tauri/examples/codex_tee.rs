//! A `codex app-server` that is the real one with a tape recorder in front of it (work order 8d77de87, `tests/codex_real.rs`).
//!
//! The backend starts this program in place of `codex` (the program is a path in its options, ADR 0020 decision 13). It runs
//! the real server with the same arguments and passes every line of both directions through, and writes each line it passed to
//! `codex-traffic.jsonl` in its working folder (the session's folder): `> ` before a line the host wrote, `< ` before one the
//! server printed. Nothing is changed or held back, so what the backend sees is what the real server sent.

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

fn main() {
    let tape = Arc::new(Mutex::new(std::fs::OpenOptions::new().create(true).append(true).open("codex-traffic.jsonl").expect("the tape can be opened")));
    let mut child = Command::new(dream_command_lib::supervisor::codex::launch::default_program())
        .args(std::env::args().skip(1))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .expect("the real codex starts");
    let mut server_in = child.stdin.take().unwrap();
    let server_out = child.stdout.take().unwrap();

    let host_tape = tape.clone();
    std::thread::spawn(move || {
        let stdin = std::io::stdin();
        for line in BufReader::new(stdin.lock()).lines() {
            let Ok(line) = line else { break };
            let _ = writeln!(host_tape.lock().unwrap(), "> {line}");
            if writeln!(server_in, "{line}").is_err() || server_in.flush().is_err() {
                break;
            }
        }
    });

    let stdout = std::io::stdout();
    for line in BufReader::new(server_out).lines() {
        let Ok(line) = line else { break };
        let _ = writeln!(tape.lock().unwrap(), "< {line}");
        let mut out = stdout.lock();
        if writeln!(out, "{line}").is_err() || out.flush().is_err() {
            break;
        }
    }
    let _ = child.wait();
}
