"""Hand-made breakages of the Codex backend source: each is applied, the Codex tests are run, and the file is put back.
A breakage the tests do not notice is a test that is missing."""
import subprocess, sys, time, shutil

import os
ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "src-tauri")
B = os.path.join(ROOT, "src", "supervisor", "codex", "backend.rs")
L = os.path.join(ROOT, "src", "supervisor", "codex", "launch.rs")
P = os.path.join(ROOT, "src", "supervisor", "codex", "protocol.rs")

M = [
 ("send keeps a turn that was never written", B, "lock(&self.shared.state).sent.remove(&id);\n        }\n        written", "}\n        written"),
 ("interrupt after stop not refused early", B, "if self.shared.stopping.load(Ordering::SeqCst) {\n            return Err(\"the session's process has ended\".to_string());\n        }\n", ""),
 ("an answer to a request not announced is accepted", B, "if state.announced.as_deref() != Some(request_id) {", "if false {"),
 ("next request never promoted after an answer", B, "let _ = lock(&self.shared.to_pump).send(Msg::Promote);\n        Ok(())", "Ok(())"),
 ("unhandled request not counted", B, "lock(&self.shared.state).declined.push(what);", "let _ = what;"),
 ("turn end does not clear the turn", B, "let declined = std::mem::take(&mut state.declined);\n                    state.clear_turn();", "let declined = std::mem::take(&mut state.declined);"),
 ("withdrawn request not said", B, "self.say(BackendEvent::ApprovalWithdrawn { request_id: key });", ""),
 ("withdrawn request not promoted", B, "self.say(BackendEvent::ApprovalWithdrawn { request_id: key });\n                        self.promote();", "self.say(BackendEvent::ApprovalWithdrawn { request_id: key });"),
 ("refused turn start reported as ok", B, "TurnEnded { ok: false, reason: Some(format!(\"the Codex server would not start", "TurnEnded { ok: true, reason: Some(format!(\"the Codex server would not start"),
 ("hidden model chosen", B, "!m.get(\"hidden\").and_then(Value::as_bool).unwrap_or(false)", "true"),
 ("resume with messages and no record starts empty", B, "if spec.resume && known_thread.is_none() && spec.had_messages {", "if false {"),
 ("resume failure with messages falls back to new thread", B, "Err(e) if spec.had_messages =>", "Err(e) if false =>"),
 ("environment not cleared", B, ".current_dir(&spec.cwd).env_clear();", ".current_dir(&spec.cwd);"),
 ("thread not recorded", B, "record.put(&spec.session_id, &thread_id)?;", ""),
 ("interrupt before turn id forgotten", B, "state.interrupt_when_known = true;\n                    return Ok(());", "return Ok(());"),
 ("words not flushed before a request", B, "if announce {\n                    self.flush_text();", "if announce {"),
 ("words not flushed before a turn end", B, "\"turn/completed\" => {\n                self.flush_text();", "\"turn/completed\" => {"),
 ("process death not a failure", B, "if !pump.reported && !shared.stopping.load(Ordering::SeqCst) {", "if false {"),
 ("stop does not kill", B, "self.shared.stopping.store(true, Ordering::SeqCst);\n        self.shared.kill();\n        lock(&self.shared.writer).take();", "self.shared.stopping.store(true, Ordering::SeqCst);\n        lock(&self.shared.writer).take();"),
 ("model from the options ignored", B, "Some(model) => model.clone(),", "Some(_) => String::from(\"x\"),"),
 ("policy ignores approvals option", L, "Approvals::AskHost => \"untrusted\",", "Approvals::AskHost => \"never\","),
 ("sandbox wider", L, "\"read-only\"\n    }", "\"workspace-write\"\n    }"),
 ("mcp servers not switched off", L, "args.push(format!(\"mcp_servers.{name}.enabled=false\"));", ""),
 ("env keeps everything", L, "if KEPT.contains(&upper.as_str()) {", "if true {"),
 ("record write not atomic (no rename)", L, "std::fs::rename(&temp, &self.file)", "std::fs::copy(&temp, &self.file).map(|_| ())"),
 ("decline is cancel", P, "{\"decision\": if allow { \"accept\" } else { \"decline\" }}", "{\"decision\": if allow { \"accept\" } else { \"cancel\" }}"),
 ("command is not Bash", P, "Asked::Command => Some(\"Bash\"),", "Asked::Command => Some(\"Edit\"),"),
 ("file change is not Edit", P, "Asked::FileChange => Some(\"Edit\"),", "Asked::FileChange => Some(\"Bash\"),"),
 ("interrupted counted as ok", P, "Some(\"interrupted\") => (false,", "Some(\"interrupted\") => (true,"),
 ("elicitation answered accept", P, "json!({\"action\": \"decline\"})", "json!({\"action\": \"accept\"})"),
 # found by the independent review of round 1 (work order dab32c88): survivors of the first tests, each now held by a test
 ("a resume does not carry the policy, the sandbox, the model or the folder", B, "let mut params = settings.clone();", "let mut params = json!({});"),
 ("the end of a dying process's stderr is shown unmasked", B, "let masked = plain(String::from_utf8_lossy(&raw).trim());", "let masked = String::from_utf8_lossy(&raw).trim().to_string();"),
 ("a turn's failure words are shown unmasked", B, "let reason = reason.map(|r| clip(&plain(&r), 1000));", "let reason = reason;"),
 ("a refused start's words are shown unmasked", B, "clip(&plain(&message), 500))),", "message)),"),
 ("a refused turn's words are shown unmasked", B, "clip(&plain(message), 500))", "message)"),
 ("a turn's end leaves its announced request in place", B, "self.pending.clear();\n        self.announced = None;\n        self.queued.clear();", "self.pending.clear();\n        self.queued.clear();"),
 ("a start that did not ask to resume reads the record", B, "(Some(record), true) => record.get(&spec.session_id)?,", "(Some(record), _) => record.get(&spec.session_id)?,"),
 ("`initialized` is not sent", B, ".write(protocol::notification(\"initialized\"), Some(CONTROL_WAIT)).map_err(|e| hello.explain(e))?;", ".write(protocol::notification(\"x\"), Some(CONTROL_WAIT)).map_err(|e| hello.explain(e))?;"),
 ("`initialize` is not sent first", B, "hello.call(\"initialize\", |id| protocol::initialize(id))?;", "hello.call(\"model/list\", |id| protocol::request(id, \"model/list\", json!({})))?;"),
 ("a text request id is quoted", B, "Value::String(s) => format!(\"codex-{s}\"),", "Value::String(s) => format!(\"codex-\\\"{s}\\\"\"),"),
 ("a request taken back is looked for by number only", B, "let key = params.get(\"requestId\").map(request_key);", "let key = params.get(\"requestId\").and_then(|v| v.as_u64()).map(|n| format!(\"codex-{n}\"));"),
 ("waiting requests are put forward last first", B, "state.queued.push_back((key.clone(), tool.clone()));", "state.queued.push_front((key.clone(), tool.clone()));"),
 ("a request taken back while it waits is still put to the owner", B, "state.queued.retain(|(id, _)| *id != key);", ""),
 ("a request is put to the owner while another is out", B, "if state.announced.is_some() {\n                None", "if false {\n                None"),
 ("the environment keeps a name that only begins like a kept one", L, "if KEPT.contains(&upper.as_str()) {", "if KEPT.iter().any(|k| upper.starts_with(k)) {"),
 ("SYSTEMROOT is not kept", L, "\"SYSTEMROOT\",", "\"SYSTEMROOT_\","),
 ("HOME is not kept", L, "\"HOME\", \"HOMEDRIVE\"", "\"HOME_\", \"HOMEDRIVE\""),
 ("SSL_CERT_FILE is not kept", L, "\"SSL_CERT_FILE\",", "\"SSL_CERT_FILE_\","),
 ("a record that cannot be read is taken for an empty one", L, "Err(e) => Err(format!(\"the thread record {} could not be read: {e}\", self.file.display())),", "Err(_) => Ok(BTreeMap::new()),"),
 ("a thread that cannot be recorded is not a failure", B, "record.put(&spec.session_id, &thread_id)?;", "let _ = record.put(&spec.session_id, &thread_id);"),
 ("the server may take for ever to answer a start", B, "let deadline = Instant::now() + self.limit;", "let deadline = Instant::now() + Duration::from_secs(3600);"),
 ("a line that is too long at start is ignored", B, "Frame::TooLong { bytes } => return Err(format!(\"the Codex server printed a line of {bytes} bytes, over the {MAX_LINE_BYTES} a session accepts\")),", "Frame::TooLong { .. } => {}"),
 ("an answer under another id is taken for the awaited one", B, "Message::Response { id: got, result } if got == json!(id) => return Ok(result),", "Message::Response { id: got, result } if got == got => return Ok(result),"),
 ("what the server said at start is dropped", B, "for message in held {\n        pump.message(message);\n    }", "let _ = held;"),
 ("a thread with no id is accepted", B, ".ok_or(\"`thread/start` answered without a thread id\")?.to_string();", ".unwrap_or(\"none\").to_string();"),
 ("a failed turn's reason is lost when a request was declined", B, "(Some(reason), false) => Some(format!(\"{reason}; {}\", declined_words(&declined))),", "(Some(_), false) => Some(declined_words(&declined)),"),
 ("the whole of stderr is kept", B, "let said = if masked.len() > STDERR_TAIL { drop_partial_start(&clip_end(masked, STDERR_TAIL)).to_string() } else { masked.to_string() };", "let said = masked.to_string();"),
 ("a last line with no end is dropped", B, "for frame in framer.finish() {\n                    pump.frame(frame);\n                }", ""),
 ("words held at the end of the process are dropped", B, "pump.flush_text();\n                let status = reap(&shared);", "let status = reap(&shared);"),
 ("words held at a failure are dropped", B, "fn fail(&mut self, reason: String) {\n        self.flush_text();", "fn fail(&mut self, reason: String) {"),
 ("a stopped backend still says things", B, "if !self.shared.stopping.load(Ordering::SeqCst) {\n            (self.sink)(event);", "if true {\n            (self.sink)(event);"),
 ("the default is to refuse", L, "approvals: Approvals::AskHost,", "approvals: Approvals::Refuse,"),
 ("a configuration that cannot be read is taken for an empty one", B, "Err(e) => return Err(format!(\"the Codex configuration {} could not be read ({e}), so its MCP servers cannot be switched off for a session\", home.join(\"config.toml\").display())),", "Err(_) => Vec::new(),"),
 ("the configuration is read when the servers are inherited", B, "if self.options.mcp_servers == McpServers::None {", "if true {"),
 ("a server whose name cannot be switched off by name is passed over", L, "if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {", "if false {"),
 ("a write that fails at start loses the process's words", B, ".write(make(id), Some(CONTROL_WAIT)).map_err(|e| self.explain(e))?;", ".write(make(id), Some(CONTROL_WAIT))?;"),

]

def run():
    # the three test files, then the unit tests inside the backend (the path of a write that fails before the process's words are read is held there)
    out, failed, code = "", [], 0
    for args in (["--test", "codex_backend", "--test", "codex_protocol", "--test", "codex_config"], ["--lib", "codex::"]):
        r = subprocess.run(["cargo", "test", *args, "--no-fail-fast"], cwd=ROOT, capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=300)
        part = (r.stdout or "") + (r.stderr or "")
        out += part
        failed += [l for l in part.splitlines() if l.startswith("test ") and l.endswith("FAILED")]
        code = code or r.returncode
        if "error[" in part or "could not compile" in part:
            break
    return code, failed, out

only = sys.argv[1:]
survivors = []
for name, path, old, new in M:
    if only and not any(o in name for o in only):
        continue
    raw = open(path, "rb").read()
    text = raw.decode().replace("\r\n", "\n")
    crlf = b"\r\n" in raw
    if old not in text:
        print(f"MISSING  {name}: the text to break is not in the file"); survivors.append(name + " (missing)"); continue
    broken = text.replace(old, new, 1)
    open(path, "wb").write((broken.replace("\n", "\r\n") if crlf else broken).encode())
    t0 = time.time()
    try:
        code, failed, out = run()
        if "error[" in out or "could not compile" in out:
            print(f"COMPILE  {name}"); survivors.append(name + " (does not compile)")
        elif code != 0:
            print(f"killed   {name}  ({len(failed)} failing, {time.time()-t0:.0f}s)")
        else:
            print(f"SURVIVED {name}"); survivors.append(name)
    except subprocess.TimeoutExpired:
        print(f"killed   {name}  (timed out: a hang is a failure)")
    finally:
        open(path, "wb").write(raw)
print("\nsurvivors:", survivors)
