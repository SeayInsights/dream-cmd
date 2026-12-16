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
 ('engine: a model that is an option is taken', 'src-tauri/src/supervisor/engine.rs', 'if model.as_deref().is_some_and(|m| !valid_model(m))', 'if model.as_deref().is_some_and(|m| false && !valid_model(m))', '--test supervisor_core a_start_with_a_model_that_is_not_a_name'),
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
 ('store: an edit clears who an agent answers to', 'src-tauri/src/agents/mod.rs', '"UPDATE agents SET name = ?2, backend = ?3, model = ?4, role = ?5 WHERE id = ?1"', '"UPDATE agents SET name = ?2, backend = ?3, model = ?4, role = ?5, orchestrator_id = NULL WHERE id = ?1"', '--test agents_store an_edit_keeps'),
 ('store: an edit is not checked', 'src-tauri/src/agents/mod.rs', '        check_fields(&changes.name, &changes.backend, &changes.model, &changes.role)?;\n', '', '--test agents_store an_edit_keeps'),
 ('store: a name has no length limit', 'src-tauri/src/agents/mod.rs', 'if !valid_field(name) || name.chars().count() > MAX_NAME {', 'if !valid_field(name) {', '--test agents_store the_limits_of'),
 ('store: a role has no length limit', 'src-tauri/src/agents/mod.rs', "if role.len() > MAX_ROLE || role.chars().any(|c| c.is_control() && c != '\\n' && c != '\\t') {", "if role.chars().any(|c| c.is_control() && c != '\\n' && c != '\\t') {", '--test agents_store the_limits_of'),
 ('store: a role may hold control characters', 'src-tauri/src/agents/mod.rs', "if role.len() > MAX_ROLE || role.chars().any(|c| c.is_control() && c != '\\n' && c != '\\t') {", 'if role.len() > MAX_ROLE {', '--test agents_store the_limits_of'),
 ('store: a backend has no length limit', 'src-tauri/src/agents/mod.rs', '!backend.is_empty() && backend.len() <= MAX_BACKEND && backend.bytes()', '!backend.is_empty() && backend.bytes()', '--test agents_store the_limits_of'),
 ('store: removal refused only for exactly one agent under it', 'src-tauri/src/agents/mod.rs', 'if !answering.is_empty() {', 'if answering.len() == 1 {', '--test agents_store removing_an_orchestrator_names'),
 ('store: links are not checked by the file', 'src-tauri/src/agents/mod.rs', 'PRAGMA synchronous = FULL; PRAGMA foreign_keys = ON', 'PRAGMA synchronous = FULL; PRAGMA foreign_keys = OFF', '--test agents_store the_file_is_kept_in_write_ahead'),
 ('store: commits are not synced', 'src-tauri/src/agents/mod.rs', 'PRAGMA synchronous = FULL; PRAGMA foreign_keys = ON', 'PRAGMA synchronous = NORMAL; PRAGMA foreign_keys = ON', '--test agents_store the_file_is_kept_in_write_ahead'),
 ('store: not in write-ahead mode', 'src-tauri/src/agents/mod.rs', 'conn.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(())).map_err(sql)?;', 'let _ = 0;', '--test agents_store the_file_is_kept_in_write_ahead'),
 ('model: any printable character is a name', 'src-tauri/src/supervisor/backend.rs', "b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b':' | b'[' | b']' | b'/')", 'b.is_ascii_graphic()', '--test agents_store the_limits_of'),
 ('model: square brackets are not a name', 'src-tauri/src/supervisor/backend.rs', "b':' | b'[' | b']' | b'/')", "b':' | b'[' | b'/')", '--test agents_store the_limits_of'),
 ('claude: a resume ignores the session model', 'src-tauri/src/supervisor/claude/backend.rs', '            Some(model) => ClaudeOptions { model: Some(model.to_string()), ..self.options.clone() },', '            Some(_) if matches!(mode, Mode::Resume) => self.options.clone(),\n            Some(model) => ClaudeOptions { model: Some(model.to_string()), ..self.options.clone() },', '--test claude_backend a_session_started_on_a_model_is_resumed'),
 ('router: an empty router says the gate holds everything', 'src-tauri/src/supervisor/router.rs', '        if limits.is_empty() {\n            return vec![GateLimit { what: "anything", why: "no backend is registered, so nothing is known about what the approval gate can hold" }];\n        }\n', '', '--test supervisor_core a_router_starts'),
 ('router: the first factory for a name wins', 'src-tauri/src/supervisor/router.rs', 'self.factories.insert(backend.to_string(), factory);', 'self.factories.entry(backend.to_string()).or_insert(factory);', '--test supervisor_core a_router_starts'),
 ('app: a provider is matched by its beginning', 'src-tauri/src/app_supervisor.rs', 'if !self.backends.contains(&agent.backend) {', 'if !self.backends.iter().any(|b| agent.backend.starts_with(b.as_str())) {', '--test app_supervisor a_session_started_as_an_agent'),
 ('app: the agents of a folder are listed by the string given', 'src-tauri/src/app_supervisor.rs', '        let project = canonical_folder(project)?;\n        self.with_agents(|store| store.list(&project))', '        let project = project.to_string();\n        self.with_agents(|store| store.list(&project))', '--test app_supervisor a_session_started_as_an_agent'),
 ('engine: a model from the log is not checked when the backend is started', 'src-tauri/src/supervisor/engine.rs', 'if live.model.as_deref().is_some_and(|m| !valid_model(m)) {\n                return Err(', 'if false && live.model.as_deref().is_some_and(|m| !valid_model(m)) {\n                return Err(', '--test supervisor_core a_model_in_a_log'),
 ('router: a resume loses the session model', 'src-tauri/src/supervisor/router.rs', 'Some(factory) => factory.start(spec, sink),', 'Some(factory) => factory.start(&StartSpec { model: if spec.resume { None } else { spec.model.clone() }, ..spec.clone() }, sink),', '--test supervisor_core a_router_starts'),
 ('store: a role is counted in characters', 'src-tauri/src/agents/mod.rs', 'if role.len() > MAX_ROLE ||', 'if role.chars().count() > MAX_ROLE ||', '--test agents_store the_limits_of'),
 ('store: a backend with a digit is refused', 'src-tauri/src/agents/mod.rs', 'b.is_ascii_lowercase() || b.is_ascii_digit() || b == b\'-\'', 'b.is_ascii_lowercase() || b == b\'-\'', '--test agents_store the_limits_of'),
 ('store: a backend with an underscore is refused', 'src-tauri/src/agents/mod.rs', 'b == b\'-\' || b == b\'_\')', 'b == b\'-\')', '--test agents_store the_limits_of'),
 ('store: a carriage return is allowed in a role', 'src-tauri/src/agents/mod.rs', 'c.is_control() && c != \'\\n\' && c != \'\\t\'', 'c.is_control() && c != \'\\n\' && c != \'\\t\' && c != \'\\r\'', '--test agents_store the_limits_of'),
 ('store: the next layout number is taken as ours', 'src-tauri/src/agents/mod.rs', 'if found > LAYOUT_VERSION && application == APPLICATION_ID {', 'if found > LAYOUT_VERSION + 1 && application == APPLICATION_ID {', '--test agents_store a_file_from_a_newer_layout'),
 ('router: only the first factory\'s limits are said', 'src-tauri/src/supervisor/router.rs', 'for factory in self.factories.values() {', 'for factory in self.factories.values().take(1) {', '--test supervisor_core a_router_starts'),
 ('app: a provider is matched by the start of its name', 'src-tauri/src/app_supervisor.rs', 'if !self.backends.contains(&agent.backend) {', 'if !self.backends.iter().any(|b| b.starts_with(&agent.backend)) {', '--test app_supervisor a_session_started_as_an_agent'),
 ('engine: a model of a log is checked more strictly than a start', 'src-tauri/src/supervisor/engine.rs', 'if live.model.as_deref().is_some_and(|m| !valid_model(m)) {', 'if live.model.as_deref().is_some_and(|m| !valid_model(m) || m.contains(\'/\')) {', '--test supervisor_core a_model_in_a_log'),
 ('model: a dot is not a name', 'src-tauri/src/supervisor/backend.rs', 'matches!(b, b\'.\' | b\'-\'', 'matches!(b, b\'-\'', '--test agents_store the_limits_of'),
 ('engine: a model of a log is refused when it is long', 'src-tauri/src/supervisor/engine.rs', 'if live.model.as_deref().is_some_and(|m| !valid_model(m)) {', 'if live.model.as_deref().is_some_and(|m| !valid_model(m) || m.len() > 100) {', '--test supervisor_core a_model_in_a_log'),
 ('engine: a model of a start is refused when it is long', 'src-tauri/src/supervisor/engine.rs', 'if model.as_deref().is_some_and(|m| !valid_model(m)) {', 'if model.as_deref().is_some_and(|m| !valid_model(m) || m.len() > 100) {', '--test supervisor_core a_model_is_a_name_the_same_way'),
 ('engine: a model of a log is only refused for a dash or a length', 'src-tauri/src/supervisor/engine.rs', 'if live.model.as_deref().is_some_and(|m| !valid_model(m)) {', 'if live.model.as_deref().is_some_and(|m| m.starts_with(\'-\') || m.len() > 128) {', '--test supervisor_core a_model_is_a_name_the_same_way'),
 ('engine: an empty model of a log is let through', 'src-tauri/src/supervisor/engine.rs', 'if live.model.as_deref().is_some_and(|m| !valid_model(m)) {', 'if live.model.as_deref().is_some_and(|m| !m.is_empty() && !valid_model(m)) {', '--test supervisor_core a_model_is_a_name_the_same_way'),
 ('engine: a model of a start is not checked when an agent is named', 'src-tauri/src/supervisor/engine.rs', 'if model.as_deref().is_some_and(|m| !valid_model(m)) {', 'if agent_id.is_none() && model.as_deref().is_some_and(|m| !valid_model(m)) {', '--test supervisor_core a_model_is_a_name_the_same_way'),
 ('engine: a model of a log is not checked for a backend that is not claude', 'src-tauri/src/supervisor/engine.rs', 'if live.model.as_deref().is_some_and(|m| !valid_model(m)) {', 'if live.backend_name == "claude" && live.model.as_deref().is_some_and(|m| !valid_model(m)) {', '--test supervisor_core a_model_is_a_name_the_same_way'),
 ('model: more punctuation is a name', 'src-tauri/src/supervisor/backend.rs', 'b\':\' | b\'[\' | b\']\' | b\'/\')', 'b\':\' | b\'[\' | b\']\' | b\'/\' | b\'%\' | b\'^\' | b\'>\' | b\'\\\'\' | b\'\\r\' | 127 | 0)', '--test supervisor_core a_model_is_a_name_the_same_way'),
 ('model: a name may not begin with a mark', 'src-tauri/src/supervisor/backend.rs', '&& !model.starts_with(\'-\')', '&& !model.starts_with([\'-\', \'.\', \'_\', \':\', \'[\', \']\', \'/\'])', '--test supervisor_core a_model_is_a_name_the_same_way'),
 ('model: a long name with a slash is refused', 'src-tauri/src/supervisor/backend.rs', '&& model.len() <= 128', '&& model.len() <= 128 && !(model.len() == 128 && model.contains(\'/\'))', '--test supervisor_core a_model_is_a_name_the_same_way'),
 ('app: an agent\'s edited model is not checked when it is started', 'src-tauri/src/supervisor/engine.rs', 'if model.as_deref().is_some_and(|m| !valid_model(m)) {', 'if agent_id.is_none() && model.as_deref().is_some_and(|m| !valid_model(m)) {', '--test app_supervisor an_agents_model_that_someone_edited'),
 ('claude: the model on the command line loses its brackets', 'src-tauri/src/supervisor/claude/launch.rs', 'args.push(model.clone());', 'args.push(model.replace("[1m]", ""));', '--test claude_backend a_session_started_on_a_model_runs_the_cli'),
 ('claude: the model on the command line is made lower case', 'src-tauri/src/supervisor/claude/launch.rs', 'args.push(model.clone());', 'args.push(model.to_lowercase());', '--test claude_backend a_session_started_on_a_model_runs_the_cli'),
 ('claude: the model on the command line is cut at 64 bytes', 'src-tauri/src/supervisor/claude/launch.rs', 'args.push(model.clone());', 'args.push(model.chars().take(64).collect::<String>());', '--test claude_backend a_session_started_on_a_model_runs_the_cli'),
 ('claude: a resumed session\'s model loses its slash', 'src-tauri/src/supervisor/claude/launch.rs', 'args.push(model.clone());', 'args.push(if matches!(mode, Mode::Resume) { model.replace(\'/\', "-") } else { model.clone() });', '--test claude_backend a_session_started_on_a_model_is_resumed'),
 ('codex: the model asked for loses its brackets', 'src-tauri/src/supervisor/codex/backend.rs', 'Some(model) => model.clone(),', 'Some(model) => model.replace("[1m]", ""),', '--test codex_backend a_session_started_on_a_model_asks'),
 ('codex: the model asked for is cut at 64 bytes', 'src-tauri/src/supervisor/codex/backend.rs', 'Some(model) => model.clone(),', 'Some(model) => model.chars().take(64).collect::<String>(),', '--test codex_backend a_session_started_on_a_model_asks'),
 ('codex: a resumed session is asked for the model lower case', 'src-tauri/src/supervisor/codex/backend.rs', 'Some(model) => model.clone(),', 'Some(model) => if spec.resume { model.to_lowercase() } else { model.clone() },', '--test codex_backend a_session_started_on_a_model_with_marks'),
 ('store: a model is stored lower case', 'src-tauri/src/agents/mod.rs', 'rusqlite::params![id, new.project, new.name, new.backend, new.model, new.role],', 'rusqlite::params![id, new.project, new.name, new.backend, new.model.as_ref().map(|m| m.to_lowercase()), new.role],', '--test agents_store a_model_with_marks'),
 ('store: a model is cut when it is edited', 'src-tauri/src/agents/mod.rs', 'rusqlite::params![id, changes.name, changes.backend, changes.model, changes.role],', 'rusqlite::params![id, changes.name, changes.backend, changes.model.as_ref().map(|m| m.chars().take(64).collect::<String>()), changes.role],', '--test agents_store a_model_with_marks'),
 ('store: a model is read back without its brackets', 'src-tauri/src/agents/mod.rs', 'model: r.get(4)?,', 'model: r.get::<_, Option<String>>(4)?.map(|m| m.replace("[1m]", "")),', '--test agents_store a_model_with_marks'),
 ('store: an edit to a model is not checked', 'src-tauri/src/agents/mod.rs', 'check_fields(&changes.name, &changes.backend, &changes.model, &changes.role)?;', 'let _ = &changes.model;', '--test agents_store a_model_with_marks'),
 ('app: an agent\'s model loses its brackets on the way to a session', 'src-tauri/src/app_supervisor.rs', 'Some(agent.id.clone()), agent.model.clone())\n    }\n\n    fn start_on', 'Some(agent.id.clone()), agent.model.clone().map(|m| m.replace("[1m]", "")))\n    }\n\n    fn start_on', '--test app_supervisor a_session_started_as_an_agent'),
 ('app: an agent\'s model is lower cased on the way to a session', 'src-tauri/src/app_supervisor.rs', 'Some(agent.id.clone()), agent.model.clone())\n    }\n\n    fn start_on', 'Some(agent.id.clone()), agent.model.clone().map(|m| m.to_lowercase()))\n    }\n\n    fn start_on', '--test app_supervisor a_session_started_as_an_agent'),
 ('app: an agent is made with a model cut at 64 bytes', 'src-tauri/src/app_supervisor.rs', 'model: model.map(str::to_string), role: role.to_string() };\n        self.with_agents', 'model: model.map(|m| m.chars().take(64).collect::<String>()), role: role.to_string() };\n        self.with_agents', '--test app_supervisor a_session_started_as_an_agent'),
 ('router: a model loses its brackets on a start', 'src-tauri/src/supervisor/router.rs', 'Some(factory) => factory.start(spec, sink),', 'Some(factory) => factory.start(&StartSpec { model: spec.model.as_ref().map(|m| m.replace("[1m]", "")), ..spec.clone() }, sink),', '--test supervisor_core a_router_starts'),
 ('router: a model is lower cased on a start', 'src-tauri/src/supervisor/router.rs', 'Some(factory) => factory.start(spec, sink),', 'Some(factory) => factory.start(&StartSpec { model: spec.model.as_ref().map(|m| m.to_lowercase()), ..spec.clone() }, sink),', '--test supervisor_core a_router_starts'),
 ('engine: the model of the session list is lower cased', 'src-tauri/src/supervisor/engine.rs', 'agent_id: l.agent_id.clone(), model: l.model.clone() }))', 'agent_id: l.agent_id.clone(), model: l.model.clone().map(|m| m.to_lowercase()) }))', '--test app_supervisor a_session_started_as_an_agent'),
 ('store: an edit lower-cases the model', 'src-tauri/src/agents/mod.rs', 'rusqlite::params![id, changes.name, changes.backend, changes.model, changes.role],', 'rusqlite::params![id, changes.name, changes.backend, changes.model.as_ref().map(|m| m.to_lowercase()), changes.role],', '--test agents_store a_model_with_marks'),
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
