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
]

def run():
    r = subprocess.run(["cargo", "test", "--test", "codex_backend", "--test", "codex_protocol", "--no-fail-fast"], cwd=ROOT, capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=420)
    out = (r.stdout or "") + (r.stderr or "")
    failed = [l for l in out.splitlines() if l.startswith("test ") and l.endswith("FAILED")]
    return r.returncode, failed, out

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
