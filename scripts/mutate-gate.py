"""scripts/mutate-gate.py (work order 8aba9518, ADR 0019): the breakages behind docs/measurements/2026-12-04-approval-gate-mutants.txt.

Breaks the approval gate, the audit log's repair and the supervisor's approval path one way at a time; the test files must fail each time; the file is restored.

The unmutated tests are run first, and the script refuses to go on unless they pass, so a KILLED is the mutant's doing.
KILLED: a test failed (or the run hung and was ended: KILLED-TIMEOUT). SURVIVED: every test passed. ERROR: it did not
compile or its old text was not found (change the mutant, never ignore it).
usage: python scripts/mutate-gate.py <result file> [first] [last]   (it edits the sources one at a time and restores them; do not use the tree meanwhile)
"""
import io
import os
import subprocess
import sys
import time

R = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))  # the repository; the script is for Windows (it uses taskkill and backslashes)
SRC = R + r"\src-tauri\src"
FILES = {
    "policy": SRC + r"\gate\policy.rs",
    "store": SRC + r"\gate\store.rs",
    "gate": SRC + r"\gate\mod.rs",
    "audit": SRC + r"\commands\audit_log.rs",
    "engine": SRC + r"\supervisor\engine.rs",
    "protocol": SRC + r"\supervisor\protocol.rs",
}
TESTS = "--test gate_policy --test gate_supervisor --test audit_log_repair --test audit_log --test supervisor_protocol --test supervisor_core"
LIMIT = 400


def run():
    # Output goes to a file and the run is waited for by its process, not by the end of a pipe: on Windows a child inherits the
    # parent's open output, so a stand-in process that a breakage left running would hold a pipe open and make a run that had
    # long failed look like a hang.
    import tempfile
    with tempfile.NamedTemporaryFile("w+", encoding="utf-8", errors="replace", suffix=".txt", delete=False) as sink:
        sink_path = sink.name
    with io.open(sink_path, "w", encoding="utf-8", errors="replace") as sink:
        p = subprocess.Popen(f"cargo test {TESTS}", cwd=R + r"\src-tauri", shell=True, stdout=sink, stderr=subprocess.STDOUT, text=True)
        try:
            p.wait(timeout=LIMIT)
            timed_out = False
        except subprocess.TimeoutExpired:
            timed_out = True
            subprocess.run(["taskkill", "/PID", str(p.pid), "/T", "/F"], capture_output=True)
            time.sleep(3)
    out = io.open(sink_path, encoding="utf-8", errors="replace").read()
    try:
        os.remove(sink_path)
    except OSError:
        pass
    if timed_out:
        return "KILLED-TIMEOUT", out
    if p.returncode == 0:
        return "SURVIVED", out
    if "could not compile" in out or "error[E" in out or ("error: " in out and "test result: FAILED" not in out):
        return "ERROR", out
    if "test result: FAILED" in out:
        return "KILLED", out
    return "ERROR", out


MUTANTS = []


def m(file, old, new, name):
    MUTANTS.append((file, old, new, name))


# ---- policy.rs: the decision
m("policy", "    if let Some(rule) = matching.iter().find(|r| r.decision == Decision::Deny) {\n        return Verdict { decision: Decision::Deny,", "    if let Some(rule) = matching.iter().find(|r| r.decision == Decision::Deny).filter(|_| false) {\n        return Verdict { decision: Decision::Deny,", "a deny rule is not looked at")
m("policy", "self.capabilities.get(&capability).copied().unwrap_or(Decision::Deny)", "self.capabilities.get(&capability).copied().unwrap_or(Decision::Ask)", "a capability a profile does not list is asked about")
m("policy", "    if decision == Decision::Allow {\n        if let Some(rule) = matching.iter().find(|r| r.decision == Decision::Ask) {", "    if false {\n        if let Some(rule) = matching.iter().find(|r| r.decision == Decision::Ask) {", "a rule that asks does not tighten an allow")
m("policy", "    } else if decision == Decision::Ask {\n        if let Some(rule) = matching.iter().find(|r| r.decision == Decision::Allow) {", "    } else if false {\n        if let Some(rule) = matching.iter().find(|r| r.decision == Decision::Allow) {", "allow always does not loosen an ask")
m("policy", "        Scope::User => true,", "        Scope::User => false,", "a rule for the user applies to no one")
m("policy", "        Scope::Session(id) => id == request.session_id,", "        Scope::Session(_) => true,", "a rule for a session applies to every session")
m("policy", "        Scope::Project(folder) => folder == request.cwd,", "        Scope::Project(_) => true,", "a rule for a project applies to every folder")
m("policy", "        Target::Tool(name) => name == request.tool,", "        Target::Tool(name) => request.tool.starts_with(name.as_str()),", "a rule for a tool matches any tool that begins with its name")
m("policy", "        Target::Capability(c) => Some(*c) == capability,", "        Target::Capability(_) => true,", "a rule for a capability matches every tool")
m("policy", "        if !git_open {", "        if false {", "a command is not held while git is restricted")
m("policy", "profile.policy(Capability::GitCommit) == Decision::Allow && profile.policy(Capability::GitPush) == Decision::Allow;", "profile.policy(Capability::GitCommit) == Decision::Allow || profile.policy(Capability::GitPush) == Decision::Allow;", "one open git capability frees commands")
m("policy", "    if capability == Some(Capability::RunCommands) && decision == Decision::Allow {", "    if capability == Some(Capability::RunCommands) {", "a denied command is softened to a question")
m("policy", "        \"Edit\" | \"Write\" | \"MultiEdit\" | \"NotebookEdit\" => Capability::EditFiles,", "        \"Edit\" | \"MultiEdit\" | \"NotebookEdit\" => Capability::EditFiles,", "Write is a tool the gate does not know")
m("policy", "        \"Bash\" | \"BashOutput\" | \"KillShell\" | \"PowerShell\" => Capability::RunCommands,", "        \"Bash\" | \"PowerShell\" => Capability::RunCommands,", "BashOutput and KillShell are tools the gate does not know")
m("policy", "        \"WebFetch\" | \"WebSearch\" => Capability::Network,", "        \"WebFetch\" => Capability::Network,", "WebSearch is a tool the gate does not know")
m("policy", "    Allow,\n    Ask,\n    /// Also what any other word means.\n    #[serde(other)]\n    Deny,", "    Ask,\n    Deny,\n    #[serde(other)]\n    Allow,", "a decision word that is not known is an allow")
m("policy", "[(ReadFiles, Allow), (EditFiles, Deny), (RunCommands, Ask), (Network, Deny)", "[(ReadFiles, Allow), (EditFiles, Allow), (RunCommands, Ask), (Network, Deny)", "the reviewer may edit")
m("policy", "(GitPush, Deny), (DreamStudio, Ask), (AgentTools, Allow)],\n        Deny,", "(GitPush, Deny), (DreamStudio, Ask), (AgentTools, Allow)],\n        Ask,", "the reviewer is asked about a tool it does not know")
m("policy", "(GitCommit, Ask), (GitPush, Deny), (DreamStudio, Ask), (AgentTools, Allow)],\n        Ask,", "(GitCommit, Ask), (GitPush, Allow), (DreamStudio, Ask), (AgentTools, Allow)],\n        Ask,", "the builder may push")
m("policy", "(DreamStudio, Ask), (AgentTools, Allow)],\n        Ask,\n    )\n}\n\n/// What a Custom", "(DreamStudio, Ask), (AgentTools, Allow)],\n        Allow,\n    )\n}\n\n/// What a Custom", "the builder is allowed a tool it does not know")

# ---- store.rs: the rules file
m("store", "Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Loaded::Missing(Rules::default()),", "Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Loaded::Unusable(\"missing\".into()),", "no file is an unusable file")
m("store", "#[serde(deny_unknown_fields)]\npub struct Rules {", "pub struct Rules {", "a field of the file that is not known is ignored")
m("store", "        if self.version != RULES_VERSION {", "        if false {", "another version of the file is read")
m("store", "            if !seen.insert(rule.id.as_str()) {", "            if false {", "two rules may share an id")
m("store", "                Scope::Session(_) => return Err(format!(\"rule {} has a session scope, which is not kept in the file (it lasts as long as the session)\", rule.id)),", "                Scope::Session(_) => {}", "a rule for a session is kept in the file")
m("store", "    rules.validate().map_err(|why| format!(\"the rules were not saved: {why}\"))?;\n", "", "rules the file would refuse to read are written")
m("store", "        std::fs::rename(&temporary, path)\n    })();", "        std::fs::copy(&temporary, path).map(|_| ())\n    })();", "the new file is copied over the old one and the temporary one is left")
m("store", "                return Loaded::Unusable(format!(\"the file is too large to read ({} bytes; the limit is {MAX_RULES_BYTES})\", meta.len()));", "                return Loaded::Missing(Rules::default());", "a file that is too large is a missing one")
m("store", "        Err(why) => Loaded::Unusable(why),", "        Err(_) => Loaded::Ok(rules),", "a rule that cannot be kept is kept")

# ---- gate/mod.rs: the gate
m("gate", "            (Decision::Deny, written) => GateOutcome::Answer { allow: false, by, audit_unavailable: written.err() },", "            (Decision::Deny, Ok(())) => GateOutcome::Answer { allow: false, by, audit_unavailable: None },\n            (Decision::Deny, Err(why)) => GateOutcome::Answer { allow: true, by, audit_unavailable: Some(why) },", "a deny that cannot be recorded is allowed")
m("gate", "GateOutcome::Answer { allow: false, by: format!(\"refused, because", "GateOutcome::Answer { allow: true, by: format!(\"refused, because", "an allow that cannot be recorded is given")
m("gate", "            (Decision::Ask, Ok(())) => GateOutcome::AskOwner,", "            (Decision::Ask, Ok(())) => GateOutcome::Answer { allow: true, by, audit_unavailable: None },", "an ask is an allow")
m("gate", "        *self.audit_problem.lock().unwrap_or_else(|e| e.into_inner()) = result.as_ref().err().cloned();", "        *self.audit_problem.lock().unwrap_or_else(|e| e.into_inner()) = None;", "the gate never says its audit log is unavailable")
m("gate", "        let decision = if allow { Decision::Allow } else { Decision::Deny };", "        let decision = Decision::Allow;", "an owner's deny is recorded as an allow")
m("gate", "            AlwaysScope::Project => Scope::Project(request.cwd.clone()),", "            AlwaysScope::Project => Scope::User,", "a rule for a project is made for the user")
m("gate", "            AlwaysScope::Session => Scope::Session(request.session_id.clone()),", "            AlwaysScope::Session => Scope::User,", "a rule for a session is made for the user")
m("gate", "        .map_err(|why| format!(\"the audit log is unavailable ({why}), so nothing was kept\"))?;", "        .unwrap_or(());", "a rule is kept though it could not be recorded")
m("gate", "            Some(verdict.decision),\n            format!(\"tool {}; request {}; decided by {by}\"", "            None,\n            format!(\"tool {}; request {}; decided by {by}\"", "the decision is not in the record")
m("gate", "            Loaded::Unusable(reason) => Verdict { decision: Decision::Deny, why: Why::RulesUnreadable(reason) },", "            Loaded::Unusable(reason) => Verdict { decision: Decision::Ask, why: Why::RulesUnreadable(reason) },", "a file that cannot be understood asks instead of denying")
m("gate", "                all.extend(self.session_rules.lock().unwrap_or_else(|e| e.into_inner()).iter().cloned());\n", "", "the rules of a session are not applied")
m("gate", "                Loaded::Unusable(why) => return Err(format!(\"the rules file is unusable ({why}), so nothing was kept\")),", "                Loaded::Unusable(_) => None,", "a rule is added to a file that cannot be read, and lost")

# ---- audit_log.rs: splitting a long detail and the repair
m("audit", "    if total > most {", "    if total >= most {", "a detail of exactly the most parts is refused")
m("audit", "        count += 1;\n        if count == MAX_FIELD_CHARS {", "        count += ch.len_utf8();\n        if count >= MAX_FIELD_CHARS {", "pieces are cut by bytes and not by characters")
m("audit", "            decision: if index == 0 { entry.decision.clone() } else { None },", "            decision: entry.decision.clone(),", "every part states the decision")
m("audit", "            what: format!(\"{} (part {} of {parts})\", entry.what, index + 1),", "            what: format!(\"{} (part {} of {parts})\", entry.what, index),", "the parts are numbered from zero")
m("audit", "filter(|d| d.chars().count() > MAX_FIELD_CHARS)", "filter(|d| d.len() > MAX_FIELD_CHARS)", "the limit of a field is in bytes")
m("audit", "    if let Some(cut) = complete_prefix(&bytes).filter(|_| broken.is_some()) {", "    if let Some(cut) = complete_prefix(&bytes).filter(|_| broken.is_some()).filter(|_| false) {", "an unfinished line is a broken chain")
m("audit", "    check(&bytes[..cut]).1.ok.then_some(cut)", "    Some(cut)", "an unfinished line after a break is set aside as if the rest were whole")
m("audit", "        Ok(existing) if existing == bytes => return Ok(()),", "        Ok(_) => return Ok(()),", "a file of the same name with other content is taken for the evidence")
m("audit", "Some(broken) => (RepairKind::BrokenChain, format!(\"audit.broken-{}.jsonl\", &sha[..16]),", "Some(broken) => (RepairKind::BrokenChain, \"audit.broken.jsonl\".to_string(),", "every broken log is kept under one name")
m("audit", "    if at.trim().is_empty() {\n        return Err(\"the repair has no time", "    if false {\n        return Err(\"the repair has no time", "a repair with no time is made")
m("audit", "            replace_log(path, &content)?;\n            return Ok(Repair { kind: RepairKind::UnfinishedLine,", "            let _ = content;\n            return Ok(Repair { kind: RepairKind::UnfinishedLine,", "an unfinished line is said to be set aside and the log is left as it was")
m("audit", "        keep_file(&folder.join(&kept_file), partial)?;", "        let _ = partial;", "an unfinished line is not kept")
m("audit", "    keep_file(&folder.join(&kept_file), &bytes)?;", "    let _ = &bytes;", "a broken log is not kept")
m("audit", "    let record = chained(0, GENESIS, entry(detail));\n    replace_log(path, line_of(&record)?.as_bytes())?;", "    let record = chained(0, GENESIS, entry(detail));", "a new log is not started after a broken one")

# ---- engine.rs and protocol.rs: the supervisor's side
m("engine", "            if allow {\n                return rej(RejectCode::LogUnavailable, format!(\"the audit log is unavailable ({why}), so the approval was not given and keeps waiting\"));", "            if !allow {\n                return rej(RejectCode::LogUnavailable, format!(\"the audit log is unavailable ({why}), so the approval was not given and keeps waiting\"));", "an owner's allow is delivered and a deny refused when the record cannot be made")
m("engine", "            (Some(pending), Some(tool)) if pending == request_id => tool.to_string(),", "            (Some(_), Some(tool)) => tool.to_string(),", "an answer to another request is taken for the waiting one")
m("engine", "                consult = Some((gate, request, generation));", "                let _ = (gate, request, generation);", "the gate is never asked")
m("engine", "                live.pending_tool = Some(tool.clone());", "                live.pending_tool = None;", "the tool of the waiting request is forgotten")
m("engine", "audit_unavailable: audit_unavailable.is_some() };", "audit_unavailable: false };", "a refusal for want of a record is not marked")
m("engine", "            return rej(RejectCode::LogUnavailable, format!(\"the rule was not kept and the approval keeps waiting: {why}\"));", "            let _ = why;", "allow always goes on when the rule was not kept")
m("engine", "            return rej(RejectCode::LogUnavailable, format!(\"the rule was kept, but this answer could not be recorded ({why}), so it was not given and the approval keeps waiting\"));", "            let _ = why;", "allow always delivers an answer that could not be recorded")
m("protocol", "        (EventKind::ApprovalDecided { .. }, WaitingApproval) => Some(Running),", "        (EventKind::ApprovalDecided { .. }, WaitingApproval) => Some(WaitingApproval),", "a decision of the gate leaves the session waiting")

# ---- found by the review's second round (the lane of test truth), none of them in the first list
m("gate", "                rules.rules.push(rule.clone());\n", "                rules.rules.clear();\n                rules.rules.push(rule.clone());\n", "an allow always deletes the rules there were")
m("gate", "                rules.rules.push(rule.clone());\n", "                rules.rules.push(rule.clone());\n                rules.profile = policy::ProfileName::Reviewer;\n", "an allow always resets the profile in use")
m("gate", "was recorded but not kept: {why}\", rule.id)));\n                    return Err(why);", "was recorded but not kept: {why}\", rule.id)));\n                    return Ok(());", "a rule that could not be saved is said to be kept")
m("gate", "                    let _ = self.write(self.entry(\"owner\", \"policy.change.failed\", scope.word(), None, format!(\"rule {} was recorded but not kept: {why}\", rule.id)));\n", "                    let _ = why.len();\n", "a rule that was recorded and not kept leaves no record of it")
m("audit", "        rename(&temporary, path)\n    })();", "        let _ = rename(&temporary, path);\n        Ok(())\n    })();", "a rename that fails is not noticed")
m("policy", "        Target::Capability(c) => Some(*c) == capability,", "        Target::Capability(c) => capability.is_none() || Some(*c) == capability,", "a rule for a capability is about every tool the gate does not know")
m("engine", ".is_some_and(|l| l.generation == generation);", ".is_some_and(|_| true);", "a gate's answer for an older start of the session is given to the new one")

# ---- found by the review's fourth round (the lane of test truth), none of them in the earlier lists
m("store", "    #[serde(default = \"custom_default\")]\n", "    #[serde(default = \"builder\")]\n", "a file that is custom with no custom profile gets the builder's policy")
m("policy", "_ if tool.starts_with(\"mcp__dream-studio__\") ||", "_ if tool.starts_with(\"mcp__dream-studio\") ||", "a tool whose name begins like a tool of Dream Studio, with a dash, is one")
m("policy", "|| tool.starts_with(\"mcp__dream_studio__\") =>", "|| tool.starts_with(\"mcp__dream_studio\") =>", "a tool whose name begins like a tool of Dream Studio, with an underscore, is one")
m("policy", "            decision = Decision::Ask;\n            why = Why::GitHeld;\n", "            return Verdict { decision: Decision::Ask, why: Why::GitHeld };\n", "a command held for git cannot be opened by the owner's allow always")
m("store", "    if text.len() as u64 > MAX_RULES_BYTES {\n        return Err(format!(\"the rules were not saved: they would be larger than {MAX_RULES_BYTES} bytes\"));\n    }\n", "", "rules larger than the limit are written")
m("policy", "#[serde(deny_unknown_fields)]\npub struct Rule {", "pub struct Rule {", "a field of a rule that is not known is ignored")
m("policy", "#[serde(deny_unknown_fields)]\npub struct ProfileSpec {", "pub struct ProfileSpec {", "a field of a custom profile that is not known is ignored")
m("gate", "                loaded => Some(loaded.rules().expect(\"a usable file has rules\").clone()),", "                Loaded::Missing(_) => return Err(\"the rules file is missing\".to_string()),\n                loaded => Some(loaded.rules().expect(\"a usable file has rules\").clone()),", "an allow always cannot be made when there is no rules file yet")

# ---- the fix of the review's fifth round (a log could grow past what can be read, and then be neither read nor repaired)
m("audit", "    if bytes.len() as u64 + buffer.len() as u64 > MAX_LOG_BYTES {", "    if false {", "a log is made larger than it can be read")
m("audit", "    bytes.saturating_add(FULL_HEADROOM_BYTES) > MAX_LOG_BYTES", "    bytes > MAX_LOG_BYTES", "a log is full only once it is past the limit")
m("audit", "        if !is_full(bytes.len() as u64) {\n            return Err(", "        if false {\n            return Err(", "a log that verifies and has room is started again")

# ---- found by the review's fifth round (the lane of test truth)
m("policy", "profile.policy(Capability::GitCommit) == Decision::Allow && profile.policy(Capability::GitPush) == Decision::Allow;", "profile.policy(Capability::GitPush) == Decision::Allow;", "a command is held for git by looking only at push")
m("policy", "        Scope::Session(id) => id == request.session_id,", "        Scope::Session(id) => request.session_id.starts_with(id.as_str()),", "a rule for a session is for every session whose name begins with it")
m("store", "        Err(e) => return Loaded::Unusable(format!(\"the file could not be looked at: {e}\")),", "        Err(_) => return Loaded::Missing(Rules::default()),", "a file that cannot be looked at is no file")
m("store", "            Err(e) => return Loaded::Unusable(format!(\"the file could not be read: {e}\")),", "            Err(_) => return Loaded::Missing(Rules::default()),", "a file that cannot be read is no file")
m("gate", "            format!(\"session:{}\", request.session_id),\n            Some(decision),", "            \"user\".to_string(),\n            Some(decision),", "an owner's answer is recorded for the user and not for its session")
m("engine", "        if let Err(why) = gate.record_owner_answer(request, true) {", "        if let Err(why) = gate.record_owner_answer(request, false) {", "an owner's allow always is recorded as a deny")

# ---- found by the review's sixth round (the honest-data and webview-boundary lanes, the same defect)
m("audit", "        if content.len() as u64 <= MAX_LOG_BYTES {", "        if true {", "a repair of an unfinished line makes the log larger than it can be read")

# ---- found by the review's seventh round (the lane of test truth)
m("policy", "        Scope::Project(folder) => folder == request.cwd,", "        Scope::Project(_) => false,", "a rule for a project applies nowhere")
m("policy", "        Scope::Session(id) => id == request.session_id,", "        Scope::Session(_) => false,", "a rule for a session applies nowhere")
m("policy", "        Target::Capability(c) => Some(*c) == capability,", "        Target::Capability(_) => false,", "a rule for a capability is about nothing")
m("policy", "        Target::Tool(name) => name == request.tool,", "        Target::Tool(_) => false,", "a rule for a tool is about nothing")
m("audit", "            Err(e) => return Err(format!(\"{name} could not be read to compare it ({e}), so nothing was changed\")),", "            Err(_) => return Ok(()),", "a kept file that cannot be read to compare is taken for the evidence")

# ---- found by the review's eighth round (the lane of test truth)
m("audit", "    replace_log(path, line_of(&record)?.as_bytes())?;", "    let _ = replace_log(path, line_of(&record)?.as_bytes());", "a repair of a broken log says it is done when the new log was not put in place")
m("audit", "            replace_log(path, &content)?;\n", "            let _ = replace_log(path, &content);\n", "a repair of an unfinished line says it is done when the new log was not put in place")
m("policy", "(GitCommit, Deny), (GitPush, Deny), (DreamStudio, Ask), (AgentTools, Allow)],\n        Deny,", "(GitCommit, Deny), (GitPush, Deny), (DreamStudio, Allow), (AgentTools, Allow)],\n        Deny,", "the reviewer may use Dream Studio")
m("policy", "(GitCommit, Ask), (GitPush, Deny), (DreamStudio, Ask), (AgentTools, Allow)],\n        Ask,", "(GitCommit, Ask), (GitPush, Deny), (DreamStudio, Allow), (AgentTools, Allow)],\n        Ask,", "the builder may use Dream Studio without asking")
m("policy", "(GitCommit, Ask), (GitPush, Ask), (DreamStudio, Ask), (AgentTools, Ask)],\n        Ask,", "(GitCommit, Ask), (GitPush, Ask), (DreamStudio, Allow), (AgentTools, Ask)],\n        Ask,", "a custom profile may use Dream Studio without asking")
m("engine", "EventKind::ApprovalAnswered { request_id: request.request_id.clone(), allow: true }, true)", "EventKind::ApprovalAnswered { request_id: request.request_id.clone(), allow: true }, false)", "an owner's allow always tells the backend no")

# ---- found by the review's ninth round (the lane of test truth)
m("gate", "        // recorded first: a rule that cannot be recorded is not kept\n", "        if persisted.is_none() {\n            self.session_rules.lock().unwrap_or_else(|e| e.into_inner()).push(rule.clone());\n        }\n", "a rule for a session is kept before it is recorded")
m("engine", "        if after != SessionState::WaitingApproval {\n            live.pending_request = None;\n            live.pending_tool = None;\n            live.claimed = None;\n        }\n", "", "a request is still waiting after the session stopped waiting for an approval")
m("engine", "        if after != SessionState::WaitingApproval {", "        if after == SessionState::Running {", "a request stops waiting only when the session runs again")
m("protocol", "    Project,\n    User,\n}\n\n/// What the owner or the interface asks", "    Project,\n    #[serde(other)]\n    User,\n}\n\n/// What the owner or the interface asks", "a scope the contract does not name is read as the whole user's")

# ---- the owner's allow is decided again, and one answer for one request (decision 11 and the claim; the owner's decision of 2026-12-11)
m("engine", "        if allow {\n            if let Recheck::Denied { why } = gate.recheck(request) {", "        if false {\n            if let Recheck::Denied { why } = gate.recheck(request) {", "an owner's allow is delivered for a request the rules now deny")
m("engine", "        if let Recheck::Denied { why } = gate.recheck(request) {\n            return rej(RejectCode::WrongState, format!(\"the gate now denies this request ({why}), so no rule was kept", "        if let (true, Recheck::Denied { why }) = (false, gate.recheck(request)) {\n            return rej(RejectCode::WrongState, format!(\"the gate now denies this request ({why}), so no rule was kept", "an allow always is made for a request the rules now deny")
m("gate", "        if verdict.decision != Decision::Deny {\n            return Recheck::Allowed;", "        if verdict.decision == Decision::Allow {\n            return Recheck::Allowed;", "an owner's allow is refused when the rules only ask")
m("gate", "            Some(Decision::Deny),\n            format!(\"the owner's allow for tool", "            Some(Decision::Allow),\n            format!(\"the owner's allow for tool", "a refusal of the owner's allow is recorded as an allow")
m("engine", "        if live.claimed.as_deref() == Some(request_id) {\n            return Err(rej(", "        if false {\n            return Err(rej(", "a second answer to a request that is being answered is taken")
m("engine", "            if live.claimed.as_deref() == Some(request_id) {\n                live.claimed = None;", "            if false {\n                live.claimed = None;", "a refused answer keeps its claim")

# ---- found by the review's eleventh round (the lane of test truth), in the code of the owner's decisions of 2026-12-11
m("gate", "    fn recheck(&self, request: &ApprovalRequest) -> Recheck {\n        let verdict = self.verdict(request);", "    fn recheck(&self, request: &ApprovalRequest) -> Recheck {\n        let verdict = self.verdict(&ApprovalRequest { session_id: String::new(), cwd: String::new(), request_id: request.request_id.clone(), tool: request.tool.clone() });", "the owner's allow is decided again without the request's folder and session")
m("engine", "EventKind::ApprovalAnswered { request_id: request.request_id.clone(), allow }, allow)", "EventKind::ApprovalAnswered { request_id: request.request_id.clone(), allow: true }, allow)", "an owner's deny is recorded in the session's log as an allow")


def main():
    out = sys.argv[1]
    only = set(int(x) for x in sys.argv[2].split(',')) if len(sys.argv) > 2 and ',' in sys.argv[2] else None
    first = 0 if only else (int(sys.argv[2]) if len(sys.argv) > 2 else 0)
    last = len(MUTANTS) if only else (int(sys.argv[3]) if len(sys.argv) > 3 else len(MUTANTS))
    print("guard run (unmutated)...", flush=True)
    status, text = run()
    if status != "SURVIVED":
        print("THE UNMUTATED TESTS DO NOT PASS:", status, flush=True)
        print(text[-3000:])
        sys.exit(2)
    print(f"guard ok; {len(MUTANTS)} mutants, running {first}..{last}", flush=True)
    rows = []
    with io.open(out, "a", encoding="utf-8") as f:
        for n, (file, old, new, name) in enumerate(MUTANTS):
            if n < first or n >= last or (only is not None and n not in only):
                continue
            path = FILES[file]
            original = io.open(path, encoding="utf-8", newline="").read()
            crlf = "\r\n" in original
            text = original.replace("\r\n", "\n")
            if text.count(old) != 1:
                row = ("ERROR", name + f" (old text found {text.count(old)} times)")
            else:
                mutated = text.replace(old, new)
                io.open(path, "w", encoding="utf-8", newline="").write(mutated.replace("\n", "\r\n") if crlf else mutated)
                try:
                    status, output = run()
                finally:
                    io.open(path, "w", encoding="utf-8", newline="").write(original)
                row = (status, name)
                if status == "ERROR":
                    f.write("# " + output[-1500:].replace("\n", "\n# ") + "\n")
            rows.append(row)
            f.write(f"{row[0]}\t{row[1]}\n")
            f.flush()
            print(n, row[0], row[1], flush=True)
    from collections import Counter
    print(Counter(r[0] for r in rows), flush=True)


main()

