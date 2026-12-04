// Records what the real `claude` CLI prints over stream-json, for work order 5180c9e9 and ADR 0018: every line, with the
// time it came, in a file. The fixtures in src-tauri/tests/fixtures/claude/ were made from its output (with the machine's
// and the account's details removed, see the README there); run it again when the CLI is updated and compare.
//
// usage: node scripts/record-claude-stream.mjs <scenario> <outfile>
//   scenarios: plain, remember, recall, interrupt, tool, tool-interrupt, tool-parallel, queued, stdin-close-idle
//   environment: PROBE_ARGS (a JSON array of extra arguments), PROBE_CWD (a folder to run in, kept), PROBE_SID,
//   PROBE_ANSWER (allow|deny: how the `tool` scenario answers a permission request)
// It costs a fraction of a cent a scenario: the cheapest model, one-word answers.
import { spawn, execFileSync } from "node:child_process";
import { mkdtempSync, writeFileSync, appendFileSync, rmSync, existsSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const scenario = process.argv[2];
const out = process.argv[3];
const env = {};
for (const [k, v] of Object.entries(process.env)) {
  if (/^CLAUDE/i.test(k) && k.toUpperCase() !== "CLAUDE_CONFIG_DIR") continue;
  env[k] = v;
}
const cwd = process.env.PROBE_CWD ?? mkdtempSync(join(tmpdir(), "dc-probe-"));
writeFileSync(out, "");
const log = (s) => appendFileSync(out, s + "\n");
const sid = process.env.PROBE_SID;
const base = ["-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose", "--include-partial-messages", "--model", "haiku", "--setting-sources", "project", "--strict-mcp-config"];
const extra = JSON.parse(process.env.PROBE_ARGS ?? "[]");
const args = [...base, ...extra];
log("# args " + JSON.stringify(args));
const t0 = Date.now();
const child = spawn("claude", args, { cwd, env, stdio: ["pipe", "pipe", "pipe"], windowsHide: true, shell: process.platform === "win32" && false });
let buf = "";
const lines = [];
child.stdout.on("data", (c) => {
  buf += c.toString("utf8");
  for (;;) {
    const i = buf.indexOf("\n");
    if (i < 0) break;
    const l = buf.slice(0, i);
    buf = buf.slice(i + 1);
    lines.push(l);
    log(`${Date.now() - t0}\t${l}`);
  }
});
child.stderr.on("data", (c) => log("# stderr " + c.toString("utf8").slice(0, 2000)));
let exited = null;
child.on("exit", (code, sig) => {
  exited = { code, sig };
  log(`# exit ${code} ${sig} after ${Date.now() - t0} ms`);
});
child.on("error", (e) => log("# spawn error " + e));
const send = (o) => child.stdin.write(JSON.stringify(o) + "\n");
const user = (text) => ({ type: "user", message: { role: "user", content: text } });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const waitFor = async (test, ms, label) => {
  const until = Date.now() + ms;
  let seen = 0;
  for (;;) {
    for (; seen < lines.length; seen++) if (test(lines[seen])) return lines[seen];
    if (exited) throw new Error(label + ": exited");
    if (Date.now() > until) throw new Error(label + ": timeout");
    await sleep(20);
  }
};
const isResult = (l) => l.includes('"type":"result"');

try {
  if (scenario === "plain") {
    send(user("Reply with exactly the one word: OK"));
    await waitFor(isResult, 60000, "result");
    child.stdin.end();
    await sleep(2000);
  } else if (scenario === "remember") {
    send(user("Remember this word: PELICAN. Reply with exactly the one word: OK"));
    await waitFor(isResult, 60000, "result");
    child.stdin.end();
    await sleep(2000);
  } else if (scenario === "recall") {
    send(user("What was the word I asked you to remember? Reply with only that word."));
    await waitFor(isResult, 60000, "result");
    child.stdin.end();
    await sleep(2000);
  } else if (scenario === "interrupt") {
    send(user("Count from 1 to 400, one number per line, no other text."));
    await waitFor((l) => l.includes("text_delta"), 60000, "first delta");
    await sleep(300);
    send({ type: "control_request", request_id: "int-1", request: { subtype: "interrupt" } });
    await waitFor(isResult, 30000, "result after interrupt").catch((e) => log("# " + e.message));
    await sleep(1500);
    // is the process still usable?
    send(user("Reply with exactly the one word: AGAIN"));
    await waitFor((l) => isResult(l) && l.includes("AGAIN"), 60000, "second turn").catch((e) => log("# " + e.message));
    child.stdin.end();
    await sleep(2000);
  } else if (scenario === "tool") {
    const target = join(cwd, "tool-ran.txt").replaceAll("\\", "/");
    send(user(`Run exactly this bash command, then reply with the one word DONE: node -e "require('fs').writeFileSync('${target}','ran')"`));
    const r = await waitFor((l) => isResult(l) || l.includes("can_use_tool") || l.includes("control_request"), 90000, "result or request");
    log("# first of result/request: " + r.slice(0, 300));
    if (!isResult(r)) {
      // a permission request from the CLI: remember it, and answer allow or deny as PROBE_ANSWER says
      const msg = JSON.parse(r);
      log("# REQUEST " + JSON.stringify(msg));
      const answer = process.env.PROBE_ANSWER ?? "deny";
      const response =
        answer === "allow"
          ? { behavior: "allow", updatedInput: msg.request.input }
          : { behavior: "deny", message: "refused by the probe" };
      send({ type: "control_response", response: { subtype: "success", request_id: msg.request_id, response } });
      await waitFor(isResult, 60000, "result after answer");
    }
    log("# tool ran: " + existsSync(join(cwd, "tool-ran.txt")));
    child.stdin.end();
    await sleep(2000);
  } else if (scenario === "queued") {
    send(user("Count from 1 to 40, one number per line, then stop."));
    await waitFor((l) => l.includes("text_delta") || l.includes("thinking"), 60000, "first output");
    await sleep(200);
    send(user("Now reply with exactly the one word: SECOND"));
    await sleep(20000);
    child.stdin.end();
    await sleep(2000);
  } else if (scenario === "tool-interrupt") {
    // a permission request is waiting; the host interrupts instead of answering. Run with PROBE_ARGS=["--permission-prompt-tool","stdio"].
    const target = join(cwd, "tool-ran.txt").replaceAll("\\", "/");
    send(user(`Run exactly this bash command, then reply with the one word DONE: node -e "require('fs').writeFileSync('${target}','ran')"`));
    const r = await waitFor((l) => l.includes("can_use_tool") || isResult(l), 90000, "request");
    log("# first: " + r.slice(0, 200));
    await sleep(500);
    send({ type: "control_request", request_id: "int-ask", request: { subtype: "interrupt" } });
    await waitFor(isResult, 30000, "result after the interrupt").catch((e) => log("# " + e.message));
    await sleep(1500);
    log("# tool ran: " + existsSync(join(cwd, "tool-ran.txt")));
    send(user("Reply with exactly the one word: AGAIN"));
    await waitFor((l) => isResult(l) && l.includes("AGAIN"), 60000, "second turn").catch((e) => log("# " + e.message));
    child.stdin.end();
    await sleep(2000);
  } else if (scenario === "tool-parallel") {
    // two tool calls in one step, so two permission requests may be outstanding at once. Answers none for 4 seconds, then allows each as it arrives.
    const a = join(cwd, "one.txt").replaceAll("\\", "/");
    const b = join(cwd, "two.txt").replaceAll("\\", "/");
    send(user(`In ONE step, make TWO separate Bash tool calls at the same time (in parallel, not one after the other): first node -e "require('fs').writeFileSync('${a}','1')" and second node -e "require('fs').writeFileSync('${b}','2')". Then reply with the one word DONE.`));
    const seen = [];
    const until = Date.now() + 120000;
    let answered = 0;
    let firstAt = 0;
    let handled = 0;
    while (Date.now() < until && !lines.some(isResult)) {
      for (; handled < lines.length; handled++) {
        const l = lines[handled];
        if (l.includes("can_use_tool")) {
          const msg = JSON.parse(l);
          seen.push({ id: msg.request_id, tool: msg.request.tool_name, input: msg.request.input, at: Date.now() - t0 });
          if (!firstAt) firstAt = Date.now();
        }
      }
      // hold every answer for four seconds after the first request, so a second request has time to arrive
      if (firstAt && Date.now() - firstAt > 4000 && answered < seen.length) {
        const msg = seen[answered];
        send({ type: "control_response", response: { subtype: "success", request_id: msg.id, response: { behavior: "allow", updatedInput: msg.input } } });
        answered++;
      }
      await sleep(50);
    }
    log("# requests seen before any answer: " + JSON.stringify(seen));
    log("# tool one ran: " + existsSync(join(cwd, "one.txt")) + " two ran: " + existsSync(join(cwd, "two.txt")));
    child.stdin.end();
    await sleep(2000);
  } else if (scenario === "stdin-close-idle") {
    await sleep(1500);
    log("# lines before any input: " + lines.length);
    child.stdin.end();
    await sleep(3000);
  }
} catch (e) {
  log("# error " + e.message);
} finally {
  if (!exited) {
    try {
      execFileSync("taskkill", ["/PID", String(child.pid), "/T", "/F"], { stdio: "ignore" });
    } catch {}
    await sleep(500);
  }
  log("# done, exited=" + JSON.stringify(exited));
  if (!process.env.PROBE_CWD) {
    try {
      rmSync(cwd, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
    } catch {}
  }
}
