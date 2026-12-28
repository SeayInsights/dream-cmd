"""scripts/mutate-claude-backend.py (work order 5180c9e9, ADR 0018): the breakages behind docs/measurements/2026-11-23-claude-backend-mutants.txt.

Breaks the Claude backend's code one way at a time; the test files must fail each time; the file is restored.

The unmutated tests are run first, and the script refuses to go on unless they pass, so a KILLED is the mutant's doing.
KILLED: a test failed (or the run hung and was ended: KILLED-TIMEOUT). SURVIVED: every test passed. ERROR: it did not
compile or its old text was not found (change the mutant, never ignore it).
usage: python scripts/mutate-claude-backend.py <result file> [first] [last]   (it edits the sources one at a time and restores them; do not use the tree meanwhile)
"""
import io
import os
import subprocess
import sys
import time

R = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))  # the repository; the script is for Windows (it uses taskkill and backslashes)
SRC = R + r"\src-tauri\src\supervisor"
FILES = {
    "stream": SRC + r"\claude\stream.rs",
    "launch": SRC + r"\claude\launch.rs",
    "batch": SRC + r"\claude\batch.rs",
    "backend": SRC + r"\claude\backend.rs",
    "protocol": SRC + r"\protocol.rs",
    "engine": SRC + r"\engine.rs",
}
TESTS = "--lib --test claude_stream --test claude_launch --test supervisor_protocol --test supervisor_core --test claude_backend --test claude_app_death"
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


# ---- stream.rs
m("stream", "if self.pending.len() + bytes.len() > MAX_LINE_BYTES {", "if self.pending.len() + bytes.len() >= MAX_LINE_BYTES {", "a line of exactly the limit is refused")
m("stream", "        if bytes.last() == Some(&b'\\r') {\n            bytes.pop();\n        }\n", "", "a carriage return stays on a line")
m("stream", "        if line.trim().is_empty() {\n            None", "        if line.is_empty() {\n            None", "a line of spaces is a line")
m("stream", "        self.line_ended().into_iter().collect()", "        Vec::new()", "the end of the output loses the last line")
m("stream", "    if !matches!(value.get(\"parent_tool_use_id\"), None | Some(Value::Null)) {\n        return None;\n    }\n", "", "a subagent's words are the session's")
m("stream", "    (!text.is_empty()).then(|| text.to_string())", "    Some(text.to_string())", "an empty delta is text")
m("stream", "    if value.get(\"is_error\").and_then(Value::as_bool) != Some(true) {", "    if true {", "a failed turn is an ok one")
m("stream", ".filter(|s| !s.is_empty() && *s != \"success\");", ".filter(|s| !s.is_empty());", "a failed turn's reason begins with success")
m("stream", ".filter(|s| !s.is_empty() && *s != \"completed\");", ".filter(|s| !s.is_empty());", "a failed turn's reason begins with completed")
m("stream", "(true, None) => \"the turn failed\".to_string(),", "(true, None) => String::new(),", "a failed turn with nothing to say has an empty reason")
m("stream", "    while !text.is_char_boundary(end) {\n        end -= 1;\n    }", "", "a cut can fall inside a character")
m("stream", "let id = value.get(\"request_id\").and_then(Value::as_str).filter(|s| !s.is_empty());", "let id = value.get(\"request_id\").and_then(Value::as_str);", "a request with an empty id is answered")
m("stream", "let tool = request.and_then(|r| r.get(\"tool_name\")).and_then(Value::as_str).filter(|s| !s.is_empty());", "let tool = request.and_then(|r| r.get(\"tool_name\")).and_then(Value::as_str);", "a tool with an empty name is asked about")
m("stream", "    if subtype != \"can_use_tool\" {", "    if false {", "every request is a request to use a tool")
m("stream", "let ok = response.get(\"subtype\").and_then(Value::as_str) == Some(\"success\");", "let ok = response.get(\"subtype\").and_then(Value::as_str) != Some(\"success\");", "an error answer is a success")
m("stream", "        \"stream_event\" => text_of(&value).map_or(Incoming::Other, Incoming::Text),", "        \"stream_event\" => Incoming::Other,", "no text is read")
m("stream", "        \"result\" => result_of(&value),", "        \"result\" => Incoming::Other,", "no result is read")
m("stream", "        \"control_response\" => response_of(&value),", "        \"control_response\" => Incoming::Other,", "no answer to a request is read")
m("stream", "    let input = request.and_then(|r| r.get(\"input\")).cloned().unwrap_or_else(|| Value::Object(Default::default()));", "    let input = Value::Null;", "the input of a tool request is dropped")

# ---- launch.rs
m("launch", "b\"dream-command/claude-session/v1/\"", "b\"dream-command/claude-session/v2/\"", "the session id is derived another way")
m("launch", "    b[6] = (b[6] & 0x0F) | 0x40;\n", "", "the version bits are not set")
m("launch", "    b[8] = (b[8] & 0x3F) | 0x80;\n", "", "the variant bits are not set")
m("launch", "        Mode::Resume => \"--resume\".to_string(),", "        Mode::Resume => \"--session-id\".to_string(),", "a resume names the session as a new one")
m("launch", "Approvals::Refuse => args.extend([\"--permission-prompts\", \"none\"]", "Approvals::Refuse => args.extend([\"--permission-prompts\", \"host\"]", "nothing-would-prompt is host-would-prompt")
m("launch", "Approvals::AskHost => args.extend([\"--permission-prompt-tool\", \"stdio\"]", "Approvals::AskHost => args.extend([\"--permission-prompts\", \"none\"]", "asking the host asks nobody")
m("launch", "    removed.sort();\n", "", "the names removed are not sorted")
m("launch", "            && !model.starts_with('-')\n", "", "a model can be an option")
m("launch", "            && model.len() <= 128\n", "", "a model has no length limit")
m("launch", "    if options.settings == Settings::Isolated {", "    if false {", "isolated settings are not isolated")
m("launch", "    if let Some(model) = &options.model {", "    if let Some(model) = &None::<String> {", "a model is never passed")

# ---- batch.rs
m("batch", "        if self.pending.len() >= MAX_BATCH_BYTES || self.window_open(now) {", "        if self.window_open(now) {", "a large batch waits for the window")
m("batch", "            Some(at) => now >= at + WINDOW,", "            Some(at) => now > at + WINDOW,", "a window ends one instant late")
m("batch", "        self.last_flush.map(|at| at + WINDOW)", "        self.last_flush", "the deadline is the last flush")
m("batch", "        self.last_flush = Some(now);\n", "", "a flush is not remembered")
m("batch", "        self.pending.push_str(text);\n        if", "        if", "words are not held")

# ---- backend.rs
m("backend", "        if spec.backend != BACKEND_NAME {", "        if false {", "another backend's name is started as Claude")
m("backend", "        if !std::path::Path::new(&spec.cwd).is_dir() {", "        if false {", "a folder that is not there is not noticed")
m("backend", "        let mode = if spec.resume {", "        let mode = if false {", "a resumed session is started as a new one")
m("backend", "        if status.success() {\n            Ok(true)", "        if status.success() {\n            Ok(false)", "a session that can be resumed is said not to")
m("backend", "        let mut command = self.command(uuid, Mode::Resume, cwd, env, None);\n        command.stdin(Stdio::null())", "        let mut command = self.command(uuid, Mode::New, cwd, env, None);\n        command.stdin(Stdio::null())", "the question whether it can be resumed is asked as a new session")
m("backend", ".current_dir(cwd).env_clear();", ".current_dir(cwd);", "the app's environment is inherited whole")
m("backend", "        command.envs(env.iter().map(|(k, v)| (k, v)));", "        command.envs(std::env::vars_os());", "the app's environment is passed")
m("backend", "    fn stop(&self) {\n        self.shared.stopping.store(true, Ordering::SeqCst);\n", "    fn stop(&self) {\n", "a stopped backend still reports its process ending")
m("backend", "        self.shared.kill();\n        // no more writes", "        // no more writes", "a stop does not end the process")
m("backend", "        self.shared.write(line, None)\n    }\n\n    fn answer_approval", "        self.shared.write(line, Some(CONTROL_WAIT))\n    }\n\n    fn answer_approval", "a turn's message is given up on after five seconds")
m("backend", "        self.shared.write(line, Some(CONTROL_WAIT))\n    }\n\n    fn stop", "        self.shared.write(line, None)\n    }\n\n    fn stop", "an interrupt waits for ever")
m("backend", "                lock(&self.shared.approvals).clear();\n", "", "requests waiting when a turn ends are still waiting")
m("backend", "                self.shared.write_later(line);", "                let _ = line;", "a request that is not about a tool is not answered")
m("backend", "            Incoming::Result { ok, reason } => {\n                self.flush_text();\n", "            Incoming::Result { ok, reason } => {\n", "words are not sent before a turn's end")
m("backend", "Frame::TooLong { bytes } => self.fail(format!(", "Frame::TooLong { bytes } => drop(format!(", "a line over the limit is ignored")
m("backend", "        self.shared.stopping.store(true, Ordering::SeqCst);\n        self.shared.kill();\n    }\n\n    fn frame", "        self.shared.stopping.store(true, Ordering::SeqCst);\n    }\n\n    fn frame", "a failed backend leaves its process running")
m("backend", "                self.say(BackendEvent::TurnEnded { ok, reason });", "                self.say(BackendEvent::TurnEnded { ok: true, reason });", "a failed turn is reported ok")
m("backend", "                if let Some(text) = self.batcher.push(&text, Instant::now()) {\n                    self.say(BackendEvent::Text(text));\n                }", "                let _ = self.batcher.push(&text, Instant::now());", "words are not said")
m("backend", "                    if let Some(text) = pump.batcher.due(Instant::now()) {\n                        pump.say(BackendEvent::Text(text));\n                    }\n", "", "held words wait for something else to happen")
m("backend", "format!(\"claude ended without being asked ({how}): {said}\")", "format!(\"claude ended without being asked ({how})\")", "what the process said when it ended is not given")
m("backend", "json!({\"type\": \"user\", \"message\": {\"role\": \"user\", \"content\": text}})", "json!({\"type\": \"usr\", \"message\": {\"role\": \"user\", \"content\": text}})", "a message is not a user message")
m("backend", "json!({\"behavior\": \"allow\", \"updatedInput\": input})", "json!({\"behavior\": \"allow\"})", "an allowed tool is not given its input back")
m("backend", "json!({\"behavior\": \"deny\", \"message\": \"The owner did not allow this.\"})", "json!({\"behavior\": \"allow\"})", "a refused tool is allowed")
m("backend", "\"request\": {\"subtype\": \"interrupt\"}", "\"request\": {\"subtype\": \"interupt\"}", "an interrupt is misspelt")
m("backend", "                if !pump.reported && !shared.stopping.load(Ordering::SeqCst) {", "                if false {", "a process that ends on its own is not a failure")
m("backend", "            format!(\"could not start {:?}: it was not found (is Claude Code installed, and is it on the PATH?)\"", "            format!(\"could not start {:?}: it was not found\"", "a missing program is not told to be on the PATH")
m("backend", "        if e.kind() == std::io::ErrorKind::NotFound {", "        if false {", "a missing program is any error")

# ---- protocol.rs
m("protocol", "        (EventKind::MessageSent { .. }, Idle) => Some(Running),", "        (EventKind::MessageSent { .. }, Idle | Running) => Some(Running),", "a message is accepted while a turn runs")


# ---- the old mutants whose text changed with the review's fixes, restated
m("stream", "reason: Some(clip(&plain(&reason), MAX_REASON_BYTES))", "reason: Some(plain(&reason))", "a reason has no size limit")
m("launch", "fn is_session_marker(upper: &str) -> bool {\n    SESSION_MARKERS.contains(&upper) ||", "fn is_session_marker(upper: &str) -> bool {\n    upper.starts_with(\"CLAUDE\") ||", "the owner's configuration directory is removed")
m("launch", "        if is_session_marker(&upper) {", "        if is_session_marker(&text) {", "a lower-case host variable is kept")
m('launch', 'approvals: Approvals::Refuse, probe_timeout: Duration::from_secs(30), trusted_folders: Vec::new() }', 'approvals: Approvals::AskHost, probe_timeout: Duration::from_secs(30), trusted_folders: Vec::new() }', 'the default asks the host')
m("launch", "settings: Settings::Owner, approvals: Approvals::Refuse, probe_timeout", "settings: Settings::Isolated, approvals: Approvals::Refuse, probe_timeout", "the default is isolated settings")
m("backend", "match self.session_exists(&uuid, &spec.cwd, &environment.kept)? {\n                true => Mode::Resume,", "match !self.session_exists(&uuid, &spec.cwd, &environment.kept)? {\n                true => Mode::Resume,", "the answer to can it be resumed is turned round")
m("backend", "        } else if err_text.contains(\"No conversation found\") || out_text.contains(\"No conversation found\") {", "        } else if true {", "any failure to resume means there was no history")
m("backend", "        command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());\n        ProcessTree::prepare(&mut command);\n        let mut child = command.spawn().map_err(|e| self.spawn_error(&e))?;\n        let tree = ProcessTree::adopt(&child);\n        let (said", "        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());\n        ProcessTree::prepare(&mut command);\n        let mut child = command.spawn().map_err(|e| self.spawn_error(&e))?;\n        let tree = ProcessTree::adopt(&child);\n        let (said", "the question whether it can be resumed leaves the CLI waiting for input")
m("backend", "        if let Some(p) = lock(&self.proc).as_mut() {\n            p.tree.kill();\n            let _ = p.child.kill();\n        }", "        if let Some(p) = lock(&self.proc).as_mut() {\n            let _ = p;\n        }", "killing the tree does nothing")
m("backend", "            approvals.forget(request_id);\n            input\n        };", "            input\n        };", "a request can be answered twice")
m("backend", "                if announce {\n                    self.flush_text();\n                    self.say(BackendEvent::ApprovalRequested { request_id, tool });", "                if announce {\n                    self.say(BackendEvent::ApprovalRequested { request_id, tool });", "words are not sent before a request")

# ---- the fixes of the review's first round
m("protocol", "(EventKind::TurnEnded { .. }, Running | WaitingApproval) => Some(Idle),", "(EventKind::TurnEnded { .. }, Running) => Some(Idle),", "a turn cannot end while an approval waits")
m('backend', '                    approvals.forget(&request_id);\n                    was_announced', '                    was_announced', 'a withdrawn request is still waiting')
m("backend", "                    if approvals.announced.is_none() {\n                        approvals.announced = Some(request_id.clone());\n                        true", "                    if true {\n                        approvals.announced = Some(request_id.clone());\n                        true", "a second request is put to the owner while the first is out")
m("backend", "        let _ = lock(&self.shared.to_pump).send(Msg::Promote);\n", "", "the request that waited is never put to the owner")
m("backend", "                false if spec.had_messages => {", "                false if false => {", "a conversation that is gone is replaced by an empty one")
m("backend", "                Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),", "                Ok(None) => std::thread::sleep(Duration::from_millis(10)),", "the question whether a session can be resumed is never given up")
m("backend", "                    // something the process started still holds its output: end it, and give the readers a moment more\n                    tree.kill();\n", "                    // something the process started still holds its output: end it, and give the readers a moment more\n", "what the CLI left running is not ended")
m("backend", "            tail.drain(..cut);", "            tail.truncate(STDERR_TAIL);", "the beginning of stderr is kept and not its end")
m("backend", "                    if Instant::now() >= deadline {\n                        p.tree.kill();\n                        let _ = p.child.kill();\n                    }", "                    if false {\n                        p.tree.kill();\n                        let _ = p.child.kill();\n                    }", "a process that closed its output is never ended")
m("backend", "                for frame in framer.finish() {\n                    pump.frame(frame);\n                }\n", "", "the last line without a line ending is not read")
m("backend", "        if !self.shared.stopping.load(Ordering::SeqCst) {\n            (self.sink)(event);\n        }", "        {\n            (self.sink)(event);\n        }", "a stopped backend goes on saying what its process says")
m("backend", "    fn fail(&mut self, reason: String) {\n        self.flush_text();\n", "    fn fail(&mut self, reason: String) {\n", "words held are lost when the backend fails")
m("backend", "    if !err.is_empty() {\n        return clip(&plain(err), 500);\n    }", "    if false {\n        return clip(&plain(err), 500);\n    }", "the CLI's long line on stdout is its words")
m('stream', "    let controls: String = strip_escape_sequences(text).chars().map(|c| if c.is_control() && c != '\\n' && c != '\\t' { '\\u{fffd}' } else { c }).collect();", '    let controls: String = strip_escape_sequences(text).chars().map(|c| c).collect();', 'control characters are kept in what the CLI said')
m("launch", "    SESSION_MARKERS.contains(&upper) || SESSION_MARKER_PREFIXES.iter().any(|p| upper.starts_with(p))", "    SESSION_MARKERS.contains(&upper)", "a family of host variables is not removed")
m("engine", "            EventKind::MessageSent { .. } => live.messages += 1,\n", "", "a message is not counted")
m("engine", "resume, had_messages: live.messages > 0, agent_id: live.agent_id.clone(), model: live.model.clone() }", "resume, had_messages: false, agent_id: live.agent_id.clone(), model: live.model.clone() }", "a backend is told no message was ever sent")
m("engine", "messages: events.iter().filter(|e| matches!(e.kind, EventKind::MessageSent { .. })).count() as u64 }", "messages: 0 }", "the messages of a log are not counted when it is opened")


# ---- the fixes of the review's second round
m("backend", "            if approvals.withdrawn.remove(request_id) {", "            if false && approvals.withdrawn.remove(request_id) {", "an answer to a request the CLI withdrew is refused as one that is not waiting and not as withdrawn")
m("backend", "                    approvals.withdrawn.insert(request_id.clone());", "                    let _ = &approvals;", "a withdrawn request is not remembered as withdrawn")
m('backend', '                    let masked = plain(String::from_utf8_lossy(&raw).trim());', '                    let masked = plain(clip_end(String::from_utf8_lossy(&raw).trim(), STDERR_TAIL).as_str());', 'the stderr is cut before its control characters are replaced')
m("stream", "    text[start..].to_string()\n}", "    text[..max.min(text.len())].to_string()\n}", "a text is cut from the back and its front kept")


# ---- the fixes of the review's third round
m("backend", "        if let Some(done) = job.done {\n            let _ = done.send(result);\n        }", "        if let Some(_done) = job.done {\n            let _ = &result;\n        }", "a message is written and never reported as written")
m("protocol", "(EventKind::AgentText { .. }, Running | WaitingApproval) => Some(Running),", "(EventKind::AgentText { .. }, Running) => Some(Running),", "words after a request are refused")


# ---- the fix of the review's fourth round
m("backend", "                        Some(id) => {\n                            approvals.withdrawn.insert(id.clone());\n                            approvals.forget(&id);\n                            true\n                        }", "                        Some(_) => false,", "words after a request leave it waiting in the backend")


# ---- the fix of the grader's objection at close
m("stream", "        return Incoming::UnknownRequest { request_id: id.to_string(), subtype: \"can_use_tool with no tool name\".to_string() };", "        return Incoming::Other;", "a tool request with no name is dropped")
m("stream", "        return Incoming::UnanswerableRequest { why: \"a request of the CLI has no id, so it cannot be answered\".to_string() };", "        return Incoming::Other;", "a request with no id is not a request")
m("backend", "            Incoming::UnanswerableRequest { why } => self.fail(format!(", "            Incoming::UnanswerableRequest { why } => drop(format!(", "a request with no id is dropped")


# ---- the round-7 improvements
m("stream", "unwrap_or_else(|| Value::Object(Default::default()));", "unwrap_or(Value::Null);", "an allow of a request with no input hands back null")


# ---- the fixes after the second grader run at close
m("stream", "    redact(&controls)\n}", "    controls\n}", "a secret in what the CLI said is kept")
m('stream', '        *next = Next::Bearer;\n        return word.to_string();', '        *next = Next::Nothing;\n        return word.to_string();', 'the word after Bearer is kept')
m('stream', '            return format!("{name}={MASK}");', '            return word.to_string();', 'the value of a key assignment is kept')
m("stream", "value.len() >= p.len() + 16", "value.len() >= p.len() + 1600", "a key that begins like one is kept")


# ---- the fixes after round 10
m("backend", "        if tail.len() > STDERR_HELD {\n            let cut = tail.len() - STDERR_HELD;", "        if tail.len() > STDERR_TAIL {\n            let cut = tail.len() - STDERR_TAIL;", "the raw stderr held is no more than is shown")
m("stream", "    let controls: String = strip_escape_sequences(text).chars()", "    let controls: String = text.chars()", "escape sequences are left in what the CLI said")
m("stream", "                // `NAME=\"value\"` and `NAME= value`: the value is the next word\n                *next = Next::Value;", "                // `NAME=\"value\"` and `NAME= value`: the value is the next word\n                *next = Next::Nothing;", "the value after NAME= is kept")
m("stream", "            if word == \"=\" || word == \":\" {\n                *next = Next::Value;", "            if word == \"=\" || word == \":\" {\n                *next = Next::Nothing;", "the value after a spaced equals sign or after the colon of a JSON key is kept")
m("stream", "        if is_secret_name(stem) {\n            *next = Next::Value;", "        if is_secret_name(stem) {\n            *next = Next::Nothing;", "the value after a name and a colon with no quotes is kept")


# ---- the fixes after round 11
m('stream', '        let after_lower = i > 0 && chars[i - 1].is_lowercase();', '        let after_lower = false;', 'a name in camel case is not known')
m("stream", "        if c == '_' || c == '-' {\n            parts.push(std::mem::take(&mut part));", "        if c == '_' {\n            parts.push(std::mem::take(&mut part));", "a name with hyphens is not known")
m("stream", "    if word.starts_with(\"--\") && is_secret_name(word) {\n        // a flag that names a secret takes it as the next word: `--api-key sk-…`\n        *next = Next::Value;", "    if word.starts_with(\"--\") && is_secret_name(word) {\n        // a flag that names a secret takes it as the next word: `--api-key sk-…`\n        *next = Next::Nothing;", "a flag's value is kept")
m("backend", "if raw.len() >= STDERR_HELD { drop_partial_start(&masked) } else { masked.as_str() };", "if false { drop_partial_start(&masked) } else { masked.as_str() };", "the partial word at the start of the held window is shown")
m("backend", "drop_partial_start(&clip_end(masked, STDERR_TAIL)).to_string()", "clip_end(masked, STDERR_TAIL)", "the partial word at the cut to what is shown is shown")


# ---- the fixes after round 12
m('stream', '        let ends_a_run = i > 0 && chars[i - 1].is_uppercase() && chars.get(i + 1).is_some_and(|n| n.is_lowercase());', '        let ends_a_run = false;', 'a name after an acronym is not known')
m('stream', '    let upper = part.trim_end_matches(|c: char| c.is_ascii_digit()).to_uppercase();', '    let upper = part.to_uppercase();', 'a name that ends in a number is not known')
m('stream', "    let singular = upper.strip_suffix('S').unwrap_or(&upper);", '    let singular = upper.as_str();', 'a name in the plural is not known')
m('stream', 'SECRET_NAME_PARTS.contains(p) || SECRET_NAME_ENDS.iter().any(|e| p.ends_with(e)))', 'SECRET_NAME_PARTS.contains(p))', 'a name whose words are run together is not known')
m('stream', 'SECRET_NAME_ENDS: [&str; 9] = ["TOKEN",', 'SECRET_NAME_ENDS: [&str; 10] = ["KEY", "TOKEN",', "a word that ends with key is a secret's name")
m('stream', '"APIKEY", "SECRETKEY", "ACCESSKEY", "PRIVATEKEY"];', '"A1", "A2", "A3", "A4"];', 'the run-together names of a key are not known')


# ---- the fixes after round 13
m('stream', 'SECRET_NAME_ENDS: [&str; 9] = ["TOKEN", "SECRET", "PASSWORD", "PASSWD", "PASSPHRASE", "APIKEY", "SECRETKEY", "ACCESSKEY", "PRIVATEKEY"];', 'SECRET_NAME_ENDS: [&str; 9] = ["TOKEN", "SECRX", "PASSWORD", "PASSWD", "PASSPHRASE", "APIKEY", "SECRETKEY", "ACCESSKEY", "PRIVATEKEY"];', 'a word that ends with secret is not a secret name')
m('stream', 'SECRET_NAME_ENDS: [&str; 9] = ["TOKEN", "SECRET", "PASSWORD", "PASSWD", "PASSPHRASE", "APIKEY", "SECRETKEY", "ACCESSKEY", "PRIVATEKEY"];', 'SECRET_NAME_ENDS: [&str; 9] = ["TOKEN", "SECRET", "PASSWOR", "PASSWD", "PASSPHRASE", "APIKEY", "SECRETKEY", "ACCESSKEY", "PRIVATEKEY"];', 'a word that ends with password is not a secret name')
m('stream', 'SECRET_NAME_ENDS: [&str; 9] = ["TOKEN", "SECRET", "PASSWORD", "PASSWD", "PASSPHRASE", "APIKEY", "SECRETKEY", "ACCESSKEY", "PRIVATEKEY"];', 'SECRET_NAME_ENDS: [&str; 9] = ["TOKEN", "SECRET", "PASSWORD", "PASSW", "PASSPHRASE", "APIKEY", "SECRETKEY", "ACCESSKEY", "PRIVATEKEY"];', 'a word that ends with passwd is not a secret name')
m('stream', 'SECRET_NAME_ENDS: [&str; 9] = ["TOKEN", "SECRET", "PASSWORD", "PASSWD", "PASSPHRASE", "APIKEY", "SECRETKEY", "ACCESSKEY", "PRIVATEKEY"];', 'SECRET_NAME_ENDS: [&str; 9] = ["TOKEN", "SECRET", "PASSWORD", "PASSWD", "PASSPHRASE", "APIKEY", "SECRETKEY", "ACCESSKE", "PRIVATEKEY"];', 'a word that ends with accesskey is not a secret name')
m('stream', '["KEY", "TOKEN", "SECRET", "PASSWORD", "PASSWD", "CREDENTIALS"];', '["KEY", "TOKEN", "SECRET", "PASSWORD", "PASSWD", "CREDENTIALX"];', 'the word credentials is not a secret name')
m('stream', 'SECRET_NAME_ENDS: [&str; 9] = ["TOKEN",', 'SECRET_NAME_ENDS: [&str; 10] = ["PASS", "TOKEN",', 'a word that ends with pass is a secret name')


# ---- the fixes after round 14
m('stream', 'const SECRET_PREFIXES: [&str; 10] = ["sk-", "ghp_", "gho_", "ghs_", "ghu_", "github_pat_", "xoxb-", "xoxp-", "xapp-", "AKIA"];', 'const SECRET_PREFIXES: [&str; 10] = ["zzzz", "ghp_", "gho_", "ghs_", "ghu_", "github_pat_", "xoxb-", "xoxp-", "xapp-", "AKIA"];', 'a key that begins with sk- is kept')
m('stream', 'const SECRET_PREFIXES: [&str; 10] = ["sk-", "ghp_", "gho_", "ghs_", "ghu_", "github_pat_", "xoxb-", "xoxp-", "xapp-", "AKIA"];', 'const SECRET_PREFIXES: [&str; 10] = ["sk-", "zzzz", "gho_", "ghs_", "ghu_", "github_pat_", "xoxb-", "xoxp-", "xapp-", "AKIA"];', 'a key that begins with ghp_ is kept')
m('stream', 'const SECRET_PREFIXES: [&str; 10] = ["sk-", "ghp_", "gho_", "ghs_", "ghu_", "github_pat_", "xoxb-", "xoxp-", "xapp-", "AKIA"];', 'const SECRET_PREFIXES: [&str; 10] = ["sk-", "ghp_", "zzzz", "ghs_", "ghu_", "github_pat_", "xoxb-", "xoxp-", "xapp-", "AKIA"];', 'a key that begins with gho_ is kept')
m('stream', 'const SECRET_PREFIXES: [&str; 10] = ["sk-", "ghp_", "gho_", "ghs_", "ghu_", "github_pat_", "xoxb-", "xoxp-", "xapp-", "AKIA"];', 'const SECRET_PREFIXES: [&str; 10] = ["sk-", "ghp_", "gho_", "zzzz", "ghu_", "github_pat_", "xoxb-", "xoxp-", "xapp-", "AKIA"];', 'a key that begins with ghs_ is kept')
m('stream', 'const SECRET_PREFIXES: [&str; 10] = ["sk-", "ghp_", "gho_", "ghs_", "ghu_", "github_pat_", "xoxb-", "xoxp-", "xapp-", "AKIA"];', 'const SECRET_PREFIXES: [&str; 10] = ["sk-", "ghp_", "gho_", "ghs_", "zzzz", "github_pat_", "xoxb-", "xoxp-", "xapp-", "AKIA"];', 'a key that begins with ghu_ is kept')
m('stream', 'const SECRET_PREFIXES: [&str; 10] = ["sk-", "ghp_", "gho_", "ghs_", "ghu_", "github_pat_", "xoxb-", "xoxp-", "xapp-", "AKIA"];', 'const SECRET_PREFIXES: [&str; 10] = ["sk-", "ghp_", "gho_", "ghs_", "ghu_", "zzzz", "xoxb-", "xoxp-", "xapp-", "AKIA"];', 'a key that begins with github_pat_ is kept')
m('stream', 'const SECRET_PREFIXES: [&str; 10] = ["sk-", "ghp_", "gho_", "ghs_", "ghu_", "github_pat_", "xoxb-", "xoxp-", "xapp-", "AKIA"];', 'const SECRET_PREFIXES: [&str; 10] = ["sk-", "ghp_", "gho_", "ghs_", "ghu_", "github_pat_", "zzzz", "xoxp-", "xapp-", "AKIA"];', 'a key that begins with xoxb- is kept')
m('stream', 'const SECRET_PREFIXES: [&str; 10] = ["sk-", "ghp_", "gho_", "ghs_", "ghu_", "github_pat_", "xoxb-", "xoxp-", "xapp-", "AKIA"];', 'const SECRET_PREFIXES: [&str; 10] = ["sk-", "ghp_", "gho_", "ghs_", "ghu_", "github_pat_", "xoxb-", "zzzz", "xapp-", "AKIA"];', 'a key that begins with xoxp- is kept')
m('stream', 'const SECRET_PREFIXES: [&str; 10] = ["sk-", "ghp_", "gho_", "ghs_", "ghu_", "github_pat_", "xoxb-", "xoxp-", "xapp-", "AKIA"];', 'const SECRET_PREFIXES: [&str; 10] = ["sk-", "ghp_", "gho_", "ghs_", "ghu_", "github_pat_", "xoxb-", "xoxp-", "zzzz", "AKIA"];', 'a key that begins with xapp- is kept')
m('stream', 'const SECRET_PREFIXES: [&str; 10] = ["sk-", "ghp_", "gho_", "ghs_", "ghu_", "github_pat_", "xoxb-", "xoxp-", "xapp-", "AKIA"];', 'const SECRET_PREFIXES: [&str; 10] = ["sk-", "ghp_", "gho_", "ghs_", "ghu_", "github_pat_", "xoxb-", "xoxp-", "xapp-", "zzzz"];', 'a key that begins with AKIA is kept')


# ---- the fixes at the close grader's third run: folder trust, a refused interrupt, a withdrawn request
m('launch', '.any(|f| f == here)', '.any(|_| true)', 'a folder is trusted whatever is listed')
m('launch', '    options.trusted_folders.iter().filter_map(|f| std::fs::canonicalize(f).ok()).any(|f| f == here)', '    options.trusted_folders.is_empty() || options.trusted_folders.iter().filter_map(|f| std::fs::canonicalize(f).ok()).any(|f| f == here)', 'an empty list trusts every folder')
m('launch', '.any(|f| f == here)', '.any(|f| here.starts_with(&f))', 'a folder inside a trusted one is trusted')
m('launch', 'filter_map(|f| std::fs::canonicalize(f).ok())', 'map(|f| f.clone())', 'a listed folder is not read as the file system has it')
m('launch', 'let Ok(here) = std::fs::canonicalize(cwd) else { return false };', 'let here = cwd.to_path_buf();', "the session's folder is not read as the file system has it")
m('launch', 'let Ok(here) = std::fs::canonicalize(cwd) else { return false };', 'let Ok(here) = std::fs::canonicalize(cwd) else { return true };', 'a folder that cannot be found is trusted')
m('launch', '(Settings::Owner, true) => "user,project,local",', '(Settings::Owner, true) => "user",', "an owner's session in a trusted folder reads only the user's settings")
m('launch', '(Settings::Owner, false) => "user",', '(Settings::Owner, false) => "user,project,local",', "an owner's session in a folder that is not trusted reads the folder's settings")
m('launch', '(Settings::Isolated, true) => "project",', '(Settings::Isolated, true) => "",', 'an isolated session in a trusted folder reads no settings')
m('launch', '(Settings::Isolated, false) => "",', '(Settings::Isolated, false) => "project",', "an isolated session in a folder that is not trusted reads the folder's settings")
m('launch', 'args.push(setting_sources(options.settings, trusted).to_string());', 'args.push(setting_sources(options.settings, true).to_string());', 'the arguments do not ask whether the folder is trusted')
m('launch', 'args.push("--strict-mcp-config".to_string());', 'args.push("--verbose".to_string());', "an isolated session keeps the owner's MCP servers")
m('backend', 'let trusted = is_trusted(&self.options, std::path::Path::new(cwd));', 'let trusted = true;', "a session's folder is taken to be trusted")
m('backend', '            Incoming::ControlResponse { ok: false, error, .. } => {\n                self.fail(format!("the CLI refused a request of this host (an interrupt): {}", error.as_deref().unwrap_or("it gave no reason")))\n            }', '            Incoming::ControlResponse { ok: false, error, .. } => {\n                let _ = error;\n            }', 'a refused interrupt is not reported')
m('backend', 'error.as_deref().unwrap_or("it gave no reason")', '"it gave no reason"', "the CLI's reason for refusing is dropped")
m('backend', 'Incoming::ControlResponse { ok: false, error, .. } => {', 'Incoming::ControlResponse { error, .. } => {', 'every answer of the CLI to a request fails the session')
m('backend', '                if was_announced {\n                    self.say(BackendEvent::ApprovalWithdrawn { request_id });\n                    self.promote();\n                }', '                if was_announced {\n                    self.promote();\n                }', 'a withdrawal is not said to the log')
m('backend', '                if was_announced {\n                    self.say(BackendEvent::ApprovalWithdrawn { request_id });\n                    self.promote();\n                }', '                if was_announced {\n                    self.say(BackendEvent::ApprovalWithdrawn { request_id });\n                }', 'a request that waited behind a withdrawn one is not put forward')
m('backend', 'return Err(format!("request {request_id:?} was withdrawn by the CLI before the answer reached it: nothing was allowed or refused"));', 'return Ok(());', 'an answer to a request the CLI withdrew is a success')
m('engine', '                if inner.live[session].pending_request.as_deref() != Some(request_id.as_str()) {\n                    return;\n                }', '                if inner.live[session].pending_request.is_none() {\n                    return;\n                }', 'a withdrawal of another request than the one that waits is recorded')
m('engine', '                if inner.live[session].pending_request.as_deref() != Some(request_id.as_str()) {\n                    return;\n                }', '                if false {\n                    return;\n                }', 'a withdrawal of a request nothing waits for is recorded')
# row 160, written again for the code as it is now (2026-12-27): the engine used to list the events that end a wait; it now ends the wait by the session state (work order c2bbd84c)
m('engine', '        if after != SessionState::WaitingApproval {', '        if after != SessionState::WaitingApproval && !matches!(kind, EventKind::ApprovalWithdrawn { .. }) {', 'a withdrawn request still waits in the supervisor')
m('protocol', '(EventKind::ApprovalWithdrawn { .. }, WaitingApproval) => Some(Running),', '(EventKind::ApprovalWithdrawn { .. }, WaitingApproval) => Some(Idle),', 'a withdrawal ends the turn')


# ---- the fixes after round 16
m('launch', '    let Ok(here) = std::fs::canonicalize(cwd) else { return false };\n    options.trusted_folders.iter().filter_map(|f| std::fs::canonicalize(f).ok()).any(|f| f == here)', '    let lexical = |p: &Path| -> std::io::Result<PathBuf> {\n        let mut out = PathBuf::new();\n        for c in p.components() {\n            match c {\n                std::path::Component::ParentDir => {\n                    out.pop();\n                }\n                other => out.push(other.as_os_str()),\n            }\n        }\n        if out.exists() { Ok(out) } else { Err(std::io::ErrorKind::NotFound.into()) }\n    };\n    let Ok(here) = lexical(cwd) else { return false };\n    options.trusted_folders.iter().filter_map(|f| lexical(f).ok()).any(|f| f == here)', 'a folder is compared by its spelling with .. folded away, and a link is not followed')
m('backend', 'let trusted = is_trusted(&self.options, std::path::Path::new(cwd));', 'let trusted = matches!(mode, Mode::Resume) || is_trusted(&self.options, std::path::Path::new(cwd));', "a resume reads a folder's settings whether or not it is trusted")
m('backend', 'let trusted = is_trusted(&self.options, std::path::Path::new(cwd));', 'let trusted = !matches!(mode, Mode::Resume) && is_trusted(&self.options, std::path::Path::new(cwd));', "a resume of a session in a trusted folder reads only the user's settings")


# ---- the fixes after round 17
m('launch', '    }\n    args\n}\n\n/// The environment a backend is given', '    }\n    if mode == Mode::Resume {\n        args.push("--setting-sources".to_string());\n        args.push("user,project,local".to_string());\n    }\n    args\n}\n\n/// The environment a backend is given', 'a resume is given a second --setting-sources that reads every source')
m('launch', '    }\n    args\n}\n\n/// The environment a backend is given', '    }\n    if mode == Mode::Resume && trusted {\n        args.push("--setting-sources".to_string());\n        args.push("user".to_string());\n    }\n    args\n}\n\n/// The environment a backend is given', "a resume in a trusted folder is given a second --setting-sources that reads the user's only")


# ---- the fixes after round 18
m('launch', '    }\n    args\n}\n\n/// The environment a backend is given', '    }\n    if mode == Mode::Resume {\n        args.push("--setting-sources=user,project,local".to_string());\n    }\n    args\n}\n\n/// The environment a backend is given', 'a resume is given a second --setting-sources=, in the form with an equals sign, that reads every source')
m('launch', '    }\n    args\n}\n\n/// The environment a backend is given', '    }\n    if mode == Mode::Resume && trusted {\n        args.push("--setting-sources=user".to_string());\n    }\n    args\n}\n\n/// The environment a backend is given', "a resume in a trusted folder is given a second --setting-sources=, in the form with an equals sign, that reads the user's only")


# ---- the fixes after round 19
m('launch', 'options.trusted_folders.iter().filter_map(|f| std::fs::canonicalize(f).ok()).any(|f| f == here)', 'options.trusted_folders.iter().filter_map(|f| std::fs::canonicalize(f).ok()).any(|f| f.parent() == here.parent() && match (f.file_name(), here.file_name()) { (Some(a), Some(b)) => b.to_string_lossy().starts_with(&*a.to_string_lossy()), _ => false })', 'a folder beside a listed one whose name begins like the listed name is trusted')
m('launch', 'options.trusted_folders.iter().filter_map(|f| std::fs::canonicalize(f).ok()).any(|f| f == here)', 'options.trusted_folders.iter().filter_map(|f| std::fs::canonicalize(f).ok()).any(|f| f.parent() == here.parent() && match (f.file_name(), here.file_name()) { (Some(a), Some(b)) => a.to_string_lossy().starts_with(&*b.to_string_lossy()), _ => false })', 'a folder beside a listed one whose name is the beginning of the listed name is trusted')


# ---- the fixes after round 20
m('launch', 'options.trusted_folders.iter().filter_map(|f| std::fs::canonicalize(f).ok()).any(|f| f == here)', 'options.trusted_folders.iter().filter_map(|f| std::fs::canonicalize(f).ok()).any(|f| match (f.file_name(), here.file_name()) { (Some(a), Some(b)) => a == b, _ => false })', 'a folder is trusted when it has the name of a listed one under any folder')
m('launch', 'options.trusted_folders.iter().filter_map(|f| std::fs::canonicalize(f).ok()).any(|f| f == here)', 'options.trusted_folders.iter().filter_map(|f| std::fs::canonicalize(f).ok()).any(|f| f.parent() == here.parent() && match (f.file_name(), here.file_name()) { (Some(a), Some(b)) => b.to_string_lossy().ends_with(&*a.to_string_lossy()), _ => false })', 'a folder beside a listed one whose name ends like the listed name is trusted')
m('launch', 'options.trusted_folders.iter().filter_map(|f| std::fs::canonicalize(f).ok()).any(|f| f == here)', 'options.trusted_folders.iter().filter_map(|f| std::fs::canonicalize(f).ok()).any(|f| f.parent() == here.parent() && match (f.file_name(), here.file_name()) { (Some(a), Some(b)) => a.to_string_lossy().ends_with(&*b.to_string_lossy()), _ => false })', 'a folder beside a listed one whose name is the end of the listed name is trusted')


# ---- the fixes after round 21
m('backend', 'const STDERR_TAIL: usize = 3500;', 'const STDERR_TAIL: usize = 3600;', 'the reason keeps the last 3600 bytes of stderr and not 3500')
m('backend', 'const STDERR_TAIL: usize = 3500;', 'const STDERR_TAIL: usize = 3400;', 'the reason keeps the last 3400 bytes of stderr and not 3500')
m('batch', 'pub const MAX_BATCH_BYTES: usize = 16 * 1024;', 'pub const MAX_BATCH_BYTES: usize = 16 * 1024 * 1024;', 'a batch of streamed text is cut at 16 MiB and not at 16 KiB')
m('batch', 'pub const MAX_BATCH_BYTES: usize = 16 * 1024;', 'pub const MAX_BATCH_BYTES: usize = 1024;', 'a batch of streamed text is cut at 1 KiB and not at 16 KiB')


# ---- the fixes after round 23
m('launch', 'const SESSION_MARKER_PREFIXES: [&str; 4] = ["CLAUDE_AGENT_SDK_", "CLAUDE_CODE_SESSION_", "CLAUDE_CODE_MESSAGING_", "CLAUDE_CODE_CHILD_"];', 'const SESSION_MARKER_PREFIXES: [&str; 3] = ["CLAUDE_AGENT_SDK_", "CLAUDE_CODE_MESSAGING_", "CLAUDE_CODE_CHILD_"];', 'the family of variables CLAUDE_CODE_SESSION_ is not removed from the environment')
m('launch', 'const SESSION_MARKER_PREFIXES: [&str; 4] = ["CLAUDE_AGENT_SDK_", "CLAUDE_CODE_SESSION_", "CLAUDE_CODE_MESSAGING_", "CLAUDE_CODE_CHILD_"];', 'const SESSION_MARKER_PREFIXES: [&str; 3] = ["CLAUDE_AGENT_SDK_", "CLAUDE_CODE_SESSION_", "CLAUDE_CODE_CHILD_"];', 'the family of variables CLAUDE_CODE_MESSAGING_ is not removed from the environment')


# ---- the fixes after round 24
m('backend', 'it was not found (is Claude Code installed, and is it on the PATH?)', 'it was not found (PATH)', 'the failure to start the CLI does not say what to check')
m('backend', 'Err("the process is not taking its input: end the session".to_string())', 'Err("the process is not taking its input".to_string())', 'the failure of a message the process does not take does not say to end the session')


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
