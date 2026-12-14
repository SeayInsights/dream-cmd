"""Hand-made breakages of what the approval gate holds in front of each backend (work order b9e78b4d): each is applied, the tests of
src-tauri/tests/enforcement_proof.rs are run, and the file is put back. A breakage the tests do not notice is a test that is missing.
Run from anywhere: python scripts/mutate-enforcement-proof.py [part of a name ...]"""
import os, subprocess, sys, time

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "src-tauri")


def R(path):
    return os.path.join(ROOT, *path.split("/"))


P = R("src/supervisor/codex/protocol.rs")
G = R("src/gate/mod.rs")
POL = R("src/gate/policy.rs")
A = R("src/commands/audit_log.rs")

M = [
 ("codex: a refusal is sent as accept", P, 'json!({"decision": if allow { "accept" } else { "decline" }})', 'json!({"decision": "accept"})'),
 ("claude: a refusal is sent as allow", R("src/supervisor/claude/backend.rs"), 'json!({"behavior": "deny", "message": "The owner did not allow this."})', 'json!({"behavior": "allow", "updatedInput": json!({})})'),
 ("codex: says another thing of the gate's limits", R("src/supervisor/codex/backend.rs"), "what: \"a command the server judges safe, such as reading a file or a folder\"", "what: \"a thing\""),
 ("claude: the owner's limit said of the folder", R("src/supervisor/claude/backend.rs"), "let limit = match self.options.settings {\n            Settings::Owner =>", "let limit = match Settings::Isolated {\n            Settings::Owner =>"),
 ("backend: the default says nothing is wrong", R("src/supervisor/backend.rs"), "vec![GateLimit { what: \"anything\"", "vec![GateLimit { what: \"nothing\""),
 ("gate: a deny is not recorded", G, "let written = self.write(entry);", "let written = if verdict.decision == Decision::Deny { drop(entry); Ok(()) } else { self.write(entry) };"),
 ("gate: the record says allow for a deny", G, "Some(verdict.decision),\n            format!(\"tool {}; request {}; decided by {by}\"", "Some(Decision::Allow),\n            format!(\"tool {}; request {}; decided by {by}\""),
 ("gate: the record names no tool", G, "format!(\"tool {}; request {}; decided by {by}\", request.tool, request.request_id)", "format!(\"request {}; decided by {by}\", request.request_id)"),
 ("gate: the record has the wrong scope", G, "format!(\"session:{}\", request.session_id),\n            Some(verdict.decision)", "format!(\"user\"),\n            Some(verdict.decision)"),
 ("gate: an allow whose record failed is delivered", G, "(_, Err(why)) => GateOutcome::Answer { allow: false, by: format!(\"refused, because the decision ({}) could not be recorded\", verdict.decision.word()), audit_unavailable: Some(why) },", "(_, Err(why)) => GateOutcome::Answer { allow: true, by, audit_unavailable: Some(why) },"),
 ("policy: a deny rule is ignored", POL, "if let Some(rule) = matching.iter().find(|r| r.decision == Decision::Deny) {", "if let Some(rule) = matching.iter().find(|r| r.decision == Decision::Deny && false) {"),
 ("audit: a gap in the sequence is not a break", A, "Some(format!(\"records are missing or reordered here: record {expected} was expected, and this is record {}\", record.seq))", "None"),
]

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
        r = subprocess.run(["cargo", "test", "--test", "enforcement_proof", "--no-fail-fast"], cwd=ROOT, capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=300)
        out = (r.stdout or "") + (r.stderr or "")
        if "could not compile" in out:
            print(f"COMPILE  {name}"); survivors.append(name + " (does not compile)")
        elif r.returncode != 0:
            failed = [l for l in out.splitlines() if l.startswith("test ") and l.endswith("FAILED")]
            print(f"killed   {name}  ({len(failed)} failing, {time.time()-t0:.0f}s)")
        else:
            print(f"SURVIVED {name}"); survivors.append(name)
    except subprocess.TimeoutExpired:
        print(f"killed   {name}  (timed out: a hang is a failure)")
    finally:
        open(path, "wb").write(raw)
print("\nsurvivors:", survivors)
