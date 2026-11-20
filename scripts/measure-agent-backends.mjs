// The agent-backend spike (work order 8245b799, ADR 0009 and ADR 0016): starts the real Claude and Codex command lines the
// way a session supervisor would, over their long-lived stdio protocols, and measures them.
//
//   node scripts/measure-agent-backends.mjs claude-cold   --repeat 3 [--settings isolated|user|user-no-hooks] [--model haiku] --out FILE
//   node scripts/measure-agent-backends.mjs claude-hooks  --out FILE            (do hooks run, and can one refuse a tool, in stream-json mode)
//   node scripts/measure-agent-backends.mjs codex-models  --out FILE            (which models this account can use)
//   node scripts/measure-agent-backends.mjs codex-cold    --repeat 3 [--model NAME] [--mcp user|none] --out FILE
//   node scripts/measure-agent-backends.mjs codex-stability --minutes 30 --every 120 --out FILE
//
// Each run is appended to the `runs` list of FILE (created if it is not there). Every turn is a one-word reply, on the
// cheapest setting the CLI offers (Claude's `haiku` alias; Codex's reasoning effort `low`), so a measurement costs a few
// cents of the owner's usage at most. A session is started so that it leaves nothing behind: Claude with
// `--no-session-persistence`, Codex with an `ephemeral` thread, both in a new empty folder. The child gets the parent's
// environment without the variables that say it is inside a Claude Code session.
//
// What it measures: milliseconds from a start or a send to the first text and to the end of the turn, and the private
// working set of the whole process tree (the memory tools of the memory work order). A time includes everything the CLI
// does on the machine, hooks included. Windows only.
import { spawn, execFileSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { collectProcesses } from "../src/tools/collectProcesses.ts";
import { selectTree } from "../src/tools/memoryMeasure.ts";
import { classifyClaudeEvent, classifyCodexMessage, JsonLineReader, scrubbedEnvironment, spread, toolResultIsError, treeMemory } from "../src/tools/agentSpike.ts";

const [mode, ...rest] = process.argv.slice(2);
const options = new Map();
for (let i = 0; i < rest.length; i += 2) {
  if (!rest[i]?.startsWith("--") || rest[i + 1] === undefined) usage(`bad argument: ${rest[i]}`);
  options.set(rest[i].slice(2), rest[i + 1]);
}
function usage(message) {
  if (message) console.error(message);
  console.error("usage: node scripts/measure-agent-backends.mjs (claude-cold | claude-hooks | codex-models | codex-cold | codex-stability) --out FILE [--repeat N] [--settings isolated|user|user-no-hooks] [--model NAME] [--mcp user|none] [--minutes M] [--every SECONDS]");
  process.exit(2);
}
if (!["claude-cold", "claude-hooks", "codex-models", "codex-cold", "codex-stability"].includes(mode ?? "")) usage("give a mode");
const OUT = options.get("out") ?? usage("give --out FILE");
const number = (name, fallback) => {
  if (!options.has(name)) return fallback;
  const n = Number(options.get(name));
  if (!Number.isFinite(n) || n <= 0) usage(`--${name} must be a positive number`);
  return n;
};
const STEP_TIMEOUT_MS = number("step-timeout", 180) * 1000;
const PROMPT = "Reply with exactly the one word: OK";

if (process.platform !== "win32") {
  console.error("this script measures process memory with the Windows tools of the memory work order");
  process.exit(2);
}

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const round = (n) => Math.round(n * 10) / 10;
const { env: childEnv, removed: removedVariables } = scrubbedEnvironment(process.env);

// ---- a child CLI with a stream of JSON lines ---------------------------------------------------------
function start(command, args, cwd, extraEnv = {}) {
  const startedAt = performance.now();
  const child = spawn(command, args, { cwd, env: { ...childEnv, ...extraEnv }, stdio: ["pipe", "pipe", "pipe"], windowsHide: true });
  const reader = new JsonLineReader();
  const events = [];
  let stderr = "";
  let exited = null;
  const take = (lines, t) => {
    for (const line of lines) events.push({ t, line });
  };
  child.stdout.on("data", (chunk) => take(reader.push(chunk), performance.now()));
  child.stdout.on("end", () => take(reader.finish(), performance.now()));
  child.stderr.on("data", (chunk) => {
    if (stderr.length < 64 * 1024) stderr += chunk.toString("utf8");
  });
  child.on("exit", (code, signal) => {
    exited = { code, signal, t: performance.now() };
  });
  child.on("error", (error) => {
    exited = { code: null, signal: null, t: performance.now(), error: String(error) };
  });
  child.stdin.on("error", () => {});
  return {
    child,
    startedAt,
    events,
    get exited() {
      return exited;
    },
    get stderr() {
      return stderr;
    },
    send(object) {
      child.stdin.write(`${JSON.stringify(object)}\n`);
    },
    /** The first event from index `from` on that `test` accepts; rejects when the time is up or the program has ended. */
    async waitFor(test, from, label, timeoutMs = STEP_TIMEOUT_MS) {
      const until = performance.now() + timeoutMs;
      for (let seen = from; ; ) {
        for (; seen < events.length; seen++) if (test(events[seen])) return events[seen];
        if (exited !== null && seen >= events.length) throw new Error(`${label}: the program ended (code ${exited.code}) before it happened. stderr: ${stderr.slice(0, 400)}`);
        if (performance.now() > until) throw new Error(`${label}: it did not happen within ${Math.round(timeoutMs / 1000)} seconds. stderr: ${stderr.slice(0, 400)}`);
        await sleep(5);
      }
    },
    kill() {
      if (exited === null) {
        try {
          execFileSync("taskkill", ["/PID", String(child.pid), "/T", "/F"], { stdio: "ignore" });
        } catch {
          // already gone
        }
      }
    }
  };
}

/** Ends the program, waits for it to be gone (it holds its folder until then), and removes the folder. */
async function cleanUp(p, cwd) {
  p.kill();
  for (let waited = 0; p.exited === null && waited < 10000; waited += 50) await sleep(50);
  try {
    rmSync(cwd, { recursive: true, force: true, maxRetries: 20, retryDelay: 250 });
  } catch (error) {
    console.error(`could not remove ${cwd}: ${error.message}`);
  }
  // Claude makes a folder for the working directory under ~/.claude/projects, even with no session kept: remove it when it holds no file
  const made = join(homedir(), ".claude", "projects", cwd.replace(/[^A-Za-z0-9]/g, "-"));
  if (made.includes("agent-spike") && existsSync(made) && !holdsAFile(made)) rmSync(made, { recursive: true, force: true });
}

function holdsAFile(dir) {
  return readdirSync(dir, { withFileTypes: true }).some((entry) => (entry.isDirectory() ? holdsAFile(join(dir, entry.name)) : true));
}

function memoryOf(p) {
  const { members } = selectTree(collectProcesses(), p.child.pid);
  return treeMemory(members);
}

const okLine = (e) => e.line.ok;
const isClaude = (kind) => (e) => okLine(e) && classifyClaudeEvent(e.line.value) === kind;

function versions() {
  const run = (command, args) => {
    try {
      return execFileSync(command, args, { encoding: "utf8", windowsHide: true }).trim().split("\n")[0];
    } catch {
      return null;
    }
  };
  return { claude: run("claude", ["--version"]), codex: run(codexExe(), ["--version"]), node: process.version };
}

function codexExe() {
  if (options.has("codex-exe")) return options.get("codex-exe");
  const found = execFileSync("where", ["codex.cmd"], { encoding: "utf8", windowsHide: true }).split(/\r?\n/)[0].trim();
  const exe = join(dirname(found), "node_modules", "@openai", "codex", "node_modules", "@openai", "codex-win32-x64", "vendor", "x86_64-pc-windows-msvc", "bin", "codex.exe");
  if (!existsSync(exe)) throw new Error(`the native codex.exe is not where the npm package puts it (${exe}); give --codex-exe`);
  return exe;
}

function codexMcpServerNames() {
  const file = join(process.env.CODEX_HOME ?? join(process.env.USERPROFILE ?? "", ".codex"), "config.toml");
  if (!existsSync(file)) return [];
  return [...readFileSync(file, "utf8").matchAll(/^\[mcp_servers\.([A-Za-z0-9_-]+)\]\s*$/gm)].map((m) => m[1]);
}

/** What the server said about starting each MCP server of the thread: name and status, the last word on each. */
function mcpStartup(session) {
  const last = new Map();
  for (const e of session.p.events) {
    const v = e.line.ok ? e.line.value : null;
    if (v?.method === "mcpServer/startupStatus/updated") last.set(v.params.name, v.params.status);
  }
  return Object.fromEntries([...last].sort());
}

function record(run) {
  const file = existsSync(OUT) ? JSON.parse(readFileSync(OUT, "utf8")) : { runs: [] };
  file.runs.push({ at: new Date().toISOString(), mode, versions: versions(), scrubbedVariables: removedVariables, ...run });
  mkdirSync(dirname(OUT), { recursive: true });
  writeFileSync(OUT, `${JSON.stringify(file, null, 2)}\n`);
}

// ---- Claude over stream-json -----------------------------------------------------------------------
function claudeArgs(settingsMode, model, extra = []) {
  const args = ["-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose", "--include-partial-messages", "--model", model, "--no-session-persistence"];
  if (settingsMode === "isolated") args.push("--setting-sources", "project", "--strict-mcp-config");
  // the owner's own settings with every hook switched off: what the hooks alone cost is the difference from `user`
  if (settingsMode === "user-no-hooks") args.push("--settings", JSON.stringify({ disableAllHooks: true }));
  return [...args, ...extra];
}

const userMessage = (text) => ({ type: "user", message: { role: "user", content: text } });

async function claudeTurn(p, text, from, t0 = performance.now()) {
  p.send(userMessage(text));
  // a turn that fails ends with a `result` and no text: say why at once, and do not wait for text
  const firstOrEnd = await p.waitFor((e) => isClaude("first-token")(e) || isClaude("result")(e), from, "first token");
  if (isClaude("result")(firstOrEnd) && firstOrEnd.line.value.is_error === true) throw new Error(`the turn failed: ${JSON.stringify(firstOrEnd.line.value.result ?? firstOrEnd.line.value.subtype ?? null).slice(0, 400)}`);
  const first = isClaude("first-token")(firstOrEnd) ? firstOrEnd : await p.waitFor(isClaude("first-token"), from, "text of the reply", 1000);
  const result = isClaude("result")(firstOrEnd) ? firstOrEnd : await p.waitFor(isClaude("result"), from, "end of the turn");
  const r = result.line.value;
  return {
    firstTokenMs: round(first.t - t0),
    resultMs: round(result.t - t0),
    isError: r.is_error === true,
    subtype: r.subtype ?? null,
    modelDurationMs: r.duration_api_ms ?? null,
    costUsd: r.total_cost_usd ?? null
  };
}

async function claudeCold() {
  const settingsMode = options.get("settings") ?? "isolated";
  if (!["isolated", "user", "user-no-hooks"].includes(settingsMode)) usage("--settings is isolated, user or user-no-hooks");
  const model = options.get("model") ?? "haiku";
  const repeats = Math.floor(number("repeat", 3));
  const warmTurns = Math.floor(number("warm-turns", 2));
  const runs = [];
  for (let n = 1; n <= repeats; n++) {
    const cwd = mkdtempSync(join(tmpdir(), "agent-spike-claude-"));
    const p = start("claude", claudeArgs(settingsMode, model), cwd);
    const run = { n, ok: false };
    try {
      // the first user message is sent at once: whether the CLI shows its init before it has one is itself a result
      const first = await claudeTurn(p, PROMPT, 0, p.startedAt);
      const init = p.events.find(isClaude("init"));
      run.spawnToInitMs = init ? round(init.t - p.startedAt) : null;
      run.cold = first;
      run.memoryAfterFirstTurn = memoryOf(p);
      run.warm = [];
      for (let w = 0; w < warmTurns; w++) run.warm.push(await claudeTurn(p, PROMPT, p.events.length));
      run.memoryAfterWarmTurns = memoryOf(p);
      run.systemSubtypes = [...new Set(p.events.filter(okLine).map((e) => e.line.value).filter((v) => v?.type === "system").map((v) => v.subtype))].sort();
      p.child.stdin.end();
      const endedBy = performance.now();
      await p.waitFor(() => false, p.events.length, "exit", 15000).catch(() => {});
      run.exitedOnStdinClose = p.exited !== null;
      run.exitMs = p.exited ? round(p.exited.t - endedBy) : null;
      run.ok = !first.isError;
    } catch (error) {
      run.error = String(error.message ?? error);
      run.stderr = p.stderr.slice(0, 400);
    } finally {
      await cleanUp(p, cwd);
    }
    runs.push(run);
    console.log(`claude-cold ${n}/${repeats}: ${run.ok ? `first token ${run.cold.firstTokenMs} ms from start, warm turns ${run.warm.map((t) => `${t.firstTokenMs} ms`).join(", ")}, ${run.memoryAfterWarmTurns.mib} MiB in ${run.memoryAfterWarmTurns.processes} processes` : `FAILED ${run.error}`}`);
  }
  const good = runs.filter((r) => r.ok);
  record({ settings: settingsMode, model, prompt: PROMPT, runs, summary: good.length === 0 ? null : { coldFirstTokenMs: spread(good.map((r) => r.cold.firstTokenMs)), warmFirstTokenMs: spread(good.flatMap((r) => r.warm.map((t) => t.firstTokenMs))), memoryMiB: spread(good.map((r) => r.memoryAfterWarmTurns.mib)) } });
  return good.length === runs.length ? 0 : 1;
}

// ---- Claude hooks over stream-json -------------------------------------------------------------------
async function claudeHooks() {
  const model = options.get("model") ?? "haiku";
  const results = [];
  for (const scenario of ["allow", "deny"]) {
    const cwd = mkdtempSync(join(tmpdir(), "agent-spike-hooks-"));
    const marks = join(cwd, "hook-marks.txt").replaceAll("\\", "/");
    const target = join(cwd, "tool-ran.txt").replaceAll("\\", "/");
    const script = join(cwd, "hook.cjs").replaceAll("\\", "/");
    // a hook that notes that it ran, and, in the deny scenario, refuses every Bash tool call before it runs
    writeFileSync(
      script,
      `const fs = require("fs");
const event = process.argv[2];
fs.appendFileSync(${JSON.stringify(marks)}, event + "\\n");
process.stdin.resume();
process.stdin.on("data", () => {});
process.stdin.on("end", () => {
  if (event === "PreToolUse" && process.argv[3] === "deny") {
    process.stdout.write(JSON.stringify({ hookSpecificOutput: { hookEventName: "PreToolUse", permissionDecision: "deny", permissionDecisionReason: "refused by the spike's hook" } }));
  }
  process.exit(0);
});
`
    );
    const hook = (event, extra = "") => [{ ...(event === "PreToolUse" || event === "PostToolUse" ? { matcher: "Bash" } : {}), hooks: [{ type: "command", command: `node "${script}" ${event}${extra}` }] }];
    const settings = join(cwd, "settings.json");
    writeFileSync(
      settings,
      JSON.stringify({ hooks: { SessionStart: hook("SessionStart"), UserPromptSubmit: hook("UserPromptSubmit"), PreToolUse: hook("PreToolUse", scenario === "deny" ? " deny" : ""), PostToolUse: hook("PostToolUse"), Stop: hook("Stop") } })
    );
    const p = start("claude", claudeArgs("isolated", model, ["--settings", settings, "--allowedTools", "Bash"]), cwd);
    const result = { scenario, ok: false };
    try {
      const command = `node -e "require('fs').writeFileSync('${target}', 'ran')"`;
      p.send(userMessage(`Run exactly this bash command, then reply with the one word DONE: ${command}`));
      await p.waitFor(isClaude("result"), 0, "end of the turn");
      result.hooksThatRan = [...new Set(readFileSync(marks, "utf8").split(/\r?\n/).filter(Boolean))].sort();
      result.toolRan = existsSync(target);
      result.toolUseSeen = p.events.some(isClaude("tool-use"));
      result.toolResultWasError = p.events.some((e) => okLine(e) && toolResultIsError(e.line.value));
      result.systemSubtypes = [...new Set(p.events.filter(okLine).map((e) => e.line.value).filter((v) => v?.type === "system").map((v) => v.subtype))].sort();
      result.ok = true;
    } catch (error) {
      result.error = String(error.message ?? error);
      result.hooksThatRan = existsSync(marks) ? [...new Set(readFileSync(marks, "utf8").split(/\r?\n/).filter(Boolean))].sort() : [];
      result.stderr = p.stderr.slice(0, 400);
    } finally {
      p.child.stdin.end();
      await sleep(500);
      await cleanUp(p, cwd);
    }
    results.push(result);
    console.log(`claude-hooks ${scenario}: ${JSON.stringify(result)}`);
  }
  record({ model, results });
  return results.every((r) => r.ok) ? 0 : 1;
}

// ---- Codex over its app server ------------------------------------------------------------------------
class CodexSession {
  constructor(cwd) {
    this.next = 1;
    this.cwd = cwd;
    const args = ["app-server", "-c", 'model_reasoning_effort="low"'];
    // `--mcp none` disables each MCP server the owner's configuration names (`mcp_servers={}` does not remove them: a
    // setting is merged into the configuration, not put in place of it); by default the session has all of them
    if ((options.get("mcp") ?? "user") === "none") for (const name of codexMcpServerNames()) args.push("-c", `mcp_servers.${name}.enabled=false`);
    this.p = start(codexExe(), args, cwd);
  }

  async request(method, params, label = method) {
    const id = this.next++;
    const from = this.p.events.length;
    this.p.send({ jsonrpc: "2.0", id, method, params });
    const reply = await this.p.waitFor((e) => okLine(e) && (classifyCodexMessage(e.line.value).kind === "response" || classifyCodexMessage(e.line.value).kind === "error") && e.line.value.id === id, from, label);
    if (classifyCodexMessage(reply.line.value).kind === "error") throw new Error(`${label}: ${JSON.stringify(reply.line.value.error).slice(0, 300)}`);
    return reply;
  }

  async open() {
    const t0 = this.p.startedAt;
    const init = await this.request("initialize", { clientInfo: { name: "dream-command-spike", title: null, version: "0" } });
    this.p.send({ jsonrpc: "2.0", method: "initialized" });
    const thread = await this.request("thread/start", { ephemeral: true, cwd: this.cwd, approvalPolicy: "never", sandbox: "read-only", ...(options.has("model") ? { model: options.get("model") } : {}) });
    const id = thread.line.value.result?.thread?.id ?? thread.line.value.result?.threadId;
    if (typeof id !== "string") throw new Error(`thread/start answered without a thread id: ${JSON.stringify(thread.line.value.result).slice(0, 300)}`);
    this.threadId = id;
    return { initializeMs: round(init.t - t0), threadStartMs: round(thread.t - t0) };
  }

  async turn(text = PROMPT) {
    const from = this.p.events.length;
    const t0 = performance.now();
    const reply = await this.request("turn/start", { threadId: this.threadId, input: [{ type: "text", text, text_elements: [] }] });
    const is = (method) => (e) => okLine(e) && classifyCodexMessage(e.line.value).method === method;
    // a turn the server refuses ends with `turn/completed` and no text: say why at once, and do not wait for text
    const firstOrEnd = await this.p.waitFor((e) => is("item/agentMessage/delta")(e) || is("turn/completed")(e), from, "first token");
    const done = is("turn/completed")(firstOrEnd) ? firstOrEnd : await this.p.waitFor(is("turn/completed"), from, "end of the turn");
    const turnStatus = done.line.value.params?.turn?.status;
    if (turnStatus !== "completed") throw new Error(`the turn ended as ${turnStatus}: ${JSON.stringify(done.line.value.params?.turn?.error ?? null).slice(0, 400)}`);
    const first = is("item/agentMessage/delta")(firstOrEnd) ? firstOrEnd : await this.p.waitFor(is("item/agentMessage/delta"), from, "text of the reply", 1000);
    const requests = this.p.events.slice(from).filter((e) => okLine(e) && classifyCodexMessage(e.line.value).kind === "server-request").map((e) => classifyCodexMessage(e.line.value).method);
    return { acceptedMs: round(reply.t - t0), firstTokenMs: round(first.t - t0), resultMs: round(done.t - t0), serverRequests: requests };
  }

  /** The last messages the server sent, cut short: what to read when a step never happened. */
  eventTail(count = 14) {
    return this.p.events.slice(-count).map((e) => {
      if (!okLine(e)) return `(not JSON) ${e.line.raw.slice(0, 120)}`;
      const m = classifyCodexMessage(e.line.value);
      const body = JSON.stringify(e.line.value.params ?? e.line.value.result ?? e.line.value.error ?? null);
      return `${m.kind} ${m.method ?? `#${m.id}`} ${body.slice(0, 220)}`;
    });
  }

  notificationMethods() {
    return [...new Set(this.p.events.filter(okLine).map((e) => classifyCodexMessage(e.line.value)).filter((m) => m.kind === "notification").map((m) => m.method))].sort();
  }
}

async function codexModels() {
  const cwd = mkdtempSync(join(tmpdir(), "agent-spike-codex-models-"));
  const session = new CodexSession(cwd);
  const run = { ok: false };
  try {
    await session.request("initialize", { clientInfo: { name: "dream-command-spike", title: null, version: "0" } });
    session.p.send({ jsonrpc: "2.0", method: "initialized" });
    const reply = await session.request("model/list", {});
    const result = reply.line.value.result ?? {};
    const list = result.data ?? result.models ?? [];
    run.models = list.map((m) => ({ id: m.id ?? m.model ?? null, hidden: m.hidden ?? null, isDefault: m.isDefault ?? m.is_default ?? null }));
    run.ok = run.models.length > 0;
  } catch (error) {
    run.error = String(error.message ?? error);
    run.eventTail = session.eventTail();
  } finally {
    session.p.child.stdin.end();
    await sleep(300);
    await cleanUp(session.p, cwd);
  }
  record(run);
  console.log(`codex-models: ${run.ok ? run.models.map((m) => m.id).join(", ") : `FAILED ${run.error}`}`);
  return run.ok ? 0 : 1;
}

async function codexCold() {
  const repeats = Math.floor(number("repeat", 3));
  const warmTurns = Math.floor(number("warm-turns", 2));
  const runs = [];
  for (let n = 1; n <= repeats; n++) {
    const cwd = mkdtempSync(join(tmpdir(), "agent-spike-codex-"));
    const session = new CodexSession(cwd);
    const run = { n, ok: false };
    try {
      Object.assign(run, await session.open());
      run.cold = await session.turn();
      run.coldFirstTokenFromStartMs = round(run.threadStartMs + run.cold.firstTokenMs);
      run.memoryAfterFirstTurn = memoryOf(session.p);
      run.warm = [];
      for (let w = 0; w < warmTurns; w++) run.warm.push(await session.turn());
      run.memoryAfterWarmTurns = memoryOf(session.p);
      run.notificationMethods = session.notificationMethods();
      run.mcpServers = mcpStartup(session);
      run.ok = true;
    } catch (error) {
      run.error = String(error.message ?? error);
      run.stderr = session.p.stderr.slice(0, 400);
      run.eventTail = session.eventTail();
    } finally {
      session.p.child.stdin.end();
      await sleep(500);
      await cleanUp(session.p, cwd);
    }
    runs.push(run);
    console.log(`codex-cold ${n}/${repeats}: ${run.ok ? `initialize ${run.initializeMs} ms, thread ${run.threadStartMs} ms, first token ${run.cold.firstTokenMs} ms after the turn was sent (${run.coldFirstTokenFromStartMs} ms from start), warm ${run.warm.map((t) => `${t.firstTokenMs} ms`).join(", ")}, ${run.memoryAfterWarmTurns.mib} MiB in ${run.memoryAfterWarmTurns.processes} processes` : `FAILED ${run.error}`}`);
  }
  const good = runs.filter((r) => r.ok);
  record({ prompt: PROMPT, effort: "low", model: options.get("model") ?? null, mcp: options.get("mcp") ?? "user", runs, summary: good.length === 0 ? null : { initializeMs: spread(good.map((r) => r.initializeMs)), coldFirstTokenFromStartMs: spread(good.map((r) => r.coldFirstTokenFromStartMs)), warmFirstTokenMs: spread(good.flatMap((r) => r.warm.map((t) => t.firstTokenMs))), memoryMiB: spread(good.map((r) => r.memoryAfterWarmTurns.mib)) } });
  return good.length === runs.length ? 0 : 1;
}

async function codexStability() {
  const minutes = number("minutes", 30);
  const everySeconds = number("every", 120);
  const cwd = mkdtempSync(join(tmpdir(), "agent-spike-codex-long-"));
  const session = new CodexSession(cwd);
  const run = { minutes, everySeconds, model: options.get("model") ?? null, mcp: options.get("mcp") ?? "user", ok: false, turns: [], memory: [] };
  const began = performance.now();
  try {
    Object.assign(run, await session.open());
    const sample = () => run.memory.push({ atMinute: round((performance.now() - began) / 60000), ...memoryOf(session.p) });
    sample();
    while (performance.now() - began < minutes * 60000) {
      const turnStarted = performance.now();
      try {
        run.turns.push({ atMinute: round((turnStarted - began) / 60000), ...(await session.turn()) });
      } catch (error) {
        run.turns.push({ atMinute: round((turnStarted - began) / 60000), error: String(error.message ?? error) });
        if (session.p.exited !== null) break;
      }
      sample();
      // stay quiet until the next turn, noting that the program is still there and what it holds
      while (performance.now() - turnStarted < everySeconds * 1000 && performance.now() - began < minutes * 60000) {
        await sleep(Math.min(30000, everySeconds * 1000));
        if (session.p.exited !== null) break;
        sample();
      }
      if (session.p.exited !== null) break;
    }
    run.stillRunningAtEnd = session.p.exited === null;
    run.exited = session.p.exited === null ? null : { code: session.p.exited.code, signal: session.p.exited.signal };
    run.ok = run.stillRunningAtEnd && run.turns.every((t) => !t.error);
    run.notificationMethods = session.notificationMethods();
    run.mcpServers = mcpStartup(session);
  } catch (error) {
    run.error = String(error.message ?? error);
    run.stderr = session.p.stderr.slice(0, 400);
  } finally {
    session.p.child.stdin.end();
    await sleep(500);
    await cleanUp(session.p, cwd);
  }
  const turns = run.turns.filter((t) => !t.error);
  run.summary = turns.length === 0 ? null : { turns: turns.length, failedTurns: run.turns.length - turns.length, firstTokenMs: spread(turns.map((t) => t.firstTokenMs)), memoryMiB: spread(run.memory.map((m) => m.mib)) };
  record(run);
  console.log(`codex-stability: ${run.ok ? "ok" : "NOT ok"}: ${JSON.stringify(run.summary)}${run.error ? ` error ${run.error}` : ""}`);
  return run.ok ? 0 : 1;
}

const code = await { "claude-cold": claudeCold, "claude-hooks": claudeHooks, "codex-models": codexModels, "codex-cold": codexCold, "codex-stability": codexStability }[mode]();
process.exit(code);
