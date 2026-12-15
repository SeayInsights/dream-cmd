"""scripts/mutate-agents.py (work order 46af24d5, ADR 0021): the breakages behind docs/measurements/2026-12-15-agents-mutants.txt.

Breaks the new code one way at a time (the agents store, the contract's agent and model, the router, the app's start of an
agent, and the refusal of the other Dream Command file); the test named for each must fail; the file is put back. A row whose
old text is not found exactly once is reported, never skipped.
usage: python scripts/mutate-agents.py <result file> [part of a name ...]   (it edits sources one at a time and restores them; do not use the tree meanwhile)
"""
import os
import subprocess
import sys

R = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))  # the repository


def cargo(args):
    p = subprocess.run(f"cargo test --manifest-path src-tauri/Cargo.toml {args}", cwd=R, shell=True, capture_output=True, text=True, encoding="utf-8", errors="replace")
    out = p.stdout + p.stderr
    if "could not compile" in out or "error[E" in out:
        return "COMPILE-ERROR"
    return "SURVIVED" if p.returncode == 0 else "KILLED"


B = [
 ('claude: session model ignored', 'src-tauri/src/supervisor/claude/backend.rs', 'Some(model) => ClaudeOptions { model: Some(model.to_string()), ..self.options.clone() },', 'Some(_) => self.options.clone(),', '--test claude_backend a_session_started_on_a_model'),
 ('codex: session model ignored', 'src-tauri/src/supervisor/codex/backend.rs', 'match spec.model.as_ref().or(self.options.model.as_ref()) {', 'match self.options.model.as_ref() {', '--test codex_backend a_session_started_on_a_model'),
 ('codex: factory model before session model', 'src-tauri/src/supervisor/codex/backend.rs', 'match spec.model.as_ref().or(self.options.model.as_ref()) {', 'match self.options.model.as_ref().or(spec.model.as_ref()) {', '--test codex_backend a_session_started_on_a_model'),
 ('engine: start event drops the agent', 'src-tauri/src/supervisor/engine.rs', 'agent_id: agent_id.clone(), model: model.clone() };', 'agent_id: None, model: model.clone() };', '--test supervisor_core a_resumed_session_starts_on'),
 ('engine: backend is started with no model', 'src-tauri/src/supervisor/engine.rs', 'agent_id: live.agent_id.clone(), model: live.model.clone() }', 'agent_id: live.agent_id.clone(), model: None }', '--test supervisor_core a_resumed_session_starts_on'),
 ('engine: replay forgets agent and model', 'src-tauri/src/supervisor/engine.rs', '=> (backend.clone(), cwd.clone(), agent_id.clone(), model.clone()),', '=> (backend.clone(), cwd.clone(), None, None),', '--test supervisor_core a_resumed_session_starts_on'),
 ('engine: a model that is an option is taken', 'src-tauri/src/supervisor/engine.rs', 'model.as_deref().is_some_and(|m| !valid_model(m))', 'model.as_deref().is_some_and(|m| false && !valid_model(m))', '--test supervisor_core a_start_with_a_model_that_is_not_a_name'),
 ('router: always the first factory', 'src-tauri/src/supervisor/router.rs', 'Some(factory) => factory.start(spec, sink),', 'Some(_) => self.factories.values().next().unwrap().start(spec, sink),', '--test supervisor_core a_router_starts_each_session'),
 ('app: agent model not passed', 'src-tauri/src/app_supervisor.rs', 'Some(agent.id.clone()), agent.model.clone())', 'Some(agent.id.clone()), None)', '--test app_supervisor a_session_started_as_an_agent'),
 ('app: unusable provider started anyway', 'src-tauri/src/app_supervisor.rs', 'if !self.backends.contains(&agent.backend) {', 'if false {', '--test app_supervisor a_session_started_as_an_agent'),
 ('app: agent id not recorded', 'src-tauri/src/app_supervisor.rs', 'Some(agent.id.clone()), agent.model.clone())', 'None, agent.model.clone())', '--test app_supervisor a_session_started_as_an_agent'),
 ('store: a ring is not noticed', 'src-tauri/src/agents/mod.rs', 'if current == id {', 'if false {', '--test agents_store an_orchestrator_is_in_the_same_project'),
 ('store: another project accepted as orchestrator', 'src-tauri/src/agents/mod.rs', 'if boss.project != agent.project {', 'if false {', '--test agents_store an_orchestrator_is_in_the_same_project'),
 ('store: an orchestrator is removed with agents under it', 'src-tauri/src/agents/mod.rs', 'if !answering.is_empty() {', 'if false {', '--test agents_store an_orchestrator_is_in_the_same_project'),
 ('store: itself as orchestrator', 'src-tauri/src/agents/mod.rs', 'if boss_id == id {', 'if false {', '--test agents_store an_orchestrator_is_in_the_same_project'),
 ('store: file with another mark taken', 'src-tauri/src/agents/mod.rs', 'if application != APPLICATION_ID && (found != 0 || application != 0 || objects > 0) {', 'if false {', '--test agents_store a_file_from_a_newer_layout'),
 ('store: newer layout taken', 'src-tauri/src/agents/mod.rs', 'if found > LAYOUT_VERSION && application == APPLICATION_ID {', 'if false {', '--test agents_store a_file_from_a_newer_layout'),
 ('store: orchestrator link outside a transaction race (deferred)', 'src-tauri/src/agents/mod.rs', 'let tx = Transaction::new(&mut self.conn, TransactionBehavior::Immediate).map_err(sql)?;\n        let agent = load(&tx, id)?.ok_or_else(|| AgentError::NotFound(id.to_string()))?;\n        if let Some(boss_id)', 'let tx = Transaction::new(&mut self.conn, TransactionBehavior::Deferred).map_err(sql)?;\n        let agent = load(&tx, id)?.ok_or_else(|| AgentError::NotFound(id.to_string()))?;\n        if let Some(boss_id)', '--test agents_store two_writers'),
 ('store: the same name in a project twice', 'src-tauri/src/agents/mod.rs', 'UNIQUE (project, name)', 'UNIQUE (id)', '--test agents_store a_name_is_taken'),
 ('log: takes the agents file', 'src-tauri/src/supervisor/event_log.rs', 'if application == crate::agents::APPLICATION_ID {', 'if false {', '--test agents_store a_file_from_a_newer_layout'),
]

result_file = sys.argv[1]
only = sys.argv[2:]
lines = []
for name, path, old, new, args in B:
    if only and not any(o in name for o in only):
        continue
    full = os.path.join(R, path)
    raw = open(full, "rb").read()
    text = raw.decode("utf-8")
    crlf = "\r\n" in text
    t = text.replace("\r\n", "\n")
    n = t.count(old)
    if n != 1:
        lines.append(f"ERROR {name}: old text found {n} times")
        continue
    mutated = t.replace(old, new)
    open(full, "wb").write((mutated.replace("\n", "\r\n") if crlf else mutated).encode("utf-8"))
    try:
        r = cargo(args)
    finally:
        open(full, "wb").write(raw)
    lines.append(f"{r.replace('survived','SURVIVED')} {name}   [{args}]")
    print(lines[-1], flush=True)
killed = sum(1 for l in lines if l.startswith("KILLED"))
lines.append(f"TOTAL {len(lines)}: {killed} killed, {len(lines) - killed} not")
open(result_file, "w", encoding="utf-8").write("\n".join(lines) + "\n")
print(lines[-1])
