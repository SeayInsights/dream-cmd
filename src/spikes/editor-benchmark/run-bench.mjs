// Runs the ADR 0003 benchmark: each editor x scenario x run in a fresh Microsoft Edge (the engine
// WebView2 uses), driven over the DevTools protocol, with memory read from Windows for the whole
// browser process tree. Usage, from the repository root, after building the pages:
//   npx vite build --config src/spikes/editor-benchmark/vite.bench.config.ts
//   node src/spikes/editor-benchmark/run-bench.mjs [--runs 3] [--out path] [--editors a,b] [--scenarios x,y]
import { spawn, execFile } from "node:child_process";
import { mkdtemp, rm, readFile, writeFile, readdir } from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";
import { startServer } from "./serve.mjs";
import { decide, editors as allEditors, scenarios as allScenarios } from "./decision.ts";

const run = promisify(execFile);
const here = path.dirname(fileURLToPath(import.meta.url));
const EDGE = "C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe";
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

const args = Object.fromEntries(
  process.argv.slice(2).reduce((pairs, arg, i, all) => (arg.startsWith("--") ? [...pairs, [arg.slice(2), all[i + 1]]] : pairs), [])
);
const runs = Number(args.runs ?? 3);
const editors = (args.editors ?? allEditors.join(",")).split(",");
const scenarios = (args.scenarios ?? allScenarios.join(",")).split(",");
const outPath = args.out ?? path.join(here, "results.json");
const TIMEOUT_MS = 60_000;

const median = (values) => {
  const sorted = [...values].sort((a, b) => a - b);
  const mid = Math.floor(sorted.length / 2);
  return sorted.length === 0 ? 0 : sorted.length % 2 ? sorted[mid] : (sorted[mid - 1] + sorted[mid]) / 2;
};

class Cdp {
  static async connect(url) {
    const socket = new WebSocket(url);
    await new Promise((resolve, reject) => {
      socket.onopen = resolve;
      socket.onerror = () => reject(new Error("DevTools socket failed"));
    });
    return new Cdp(socket);
  }
  constructor(socket) {
    this.socket = socket;
    this.nextId = 1;
    this.pending = new Map();
    socket.onmessage = (event) => {
      const message = JSON.parse(event.data);
      const waiter = message.id ? this.pending.get(message.id) : null;
      if (!waiter) return;
      this.pending.delete(message.id);
      if (message.error) waiter.reject(new Error(message.error.message));
      else waiter.resolve(message.result);
    };
  }
  send(method, params = {}, sessionId) {
    const id = this.nextId++;
    return new Promise((resolve, reject) => {
      this.pending.set(id, { resolve, reject });
      this.socket.send(JSON.stringify({ id, method, params, sessionId }));
    });
  }
  close() {
    this.socket.close();
  }
}

async function launchEdge() {
  const dir = await mkdtemp(path.join(os.tmpdir(), "edge-bench-"));
  const child = spawn(
    EDGE,
    [
      "--headless=new",
      "--remote-debugging-port=0",
      `--user-data-dir=${dir}`,
      "--no-first-run",
      "--no-default-browser-check",
      "--disable-extensions",
      "--disable-sync",
      "--disable-background-networking",
      "--disable-component-update",
      "--mute-audio",
      "--window-size=1280,800",
      "--enable-precise-memory-info",
      "about:blank"
    ],
    { stdio: "ignore", windowsHide: true }
  );
  const portFile = path.join(dir, "DevToolsActivePort");
  for (let i = 0; i < 100; i++) {
    try {
      const [port, wsPath] = (await readFile(portFile, "utf8")).split(/\r?\n/);
      if (port && wsPath) return { child, dir, port, wsPath };
    } catch {
      /* not written yet */
    }
    await sleep(200);
  }
  throw new Error("Edge did not report a DevTools port");
}

async function stopEdge({ child, dir }) {
  try {
    await run("taskkill", ["/PID", String(child.pid), "/T", "/F"]);
  } catch {
    /* already gone */
  }
  for (let i = 0; i < 10; i++) {
    try {
      await rm(dir, { recursive: true, force: true });
      return;
    } catch {
      await sleep(500);
    }
  }
}

// Private working set of every process whose command line carries this instance's profile directory.
async function sampleMemory(dir) {
  const script = `
$dir = '${dir.replace(/'/g, "''")}'
$ids = @(Get-CimInstance Win32_Process -Filter "Name='msedge.exe'" | Where-Object { $_.CommandLine -like "*$dir*" } | ForEach-Object { $_.ProcessId })
$rows = @(Get-CimInstance Win32_PerfFormattedData_PerfProc_Process | Where-Object { $ids -contains $_.IDProcess })
[pscustomobject]@{ count = $rows.Count; privateBytes = [int64](($rows | Measure-Object WorkingSetPrivate -Sum).Sum); workingSetBytes = [int64](($rows | Measure-Object WorkingSet -Sum).Sum) } | ConvertTo-Json -Compress`;
  const { stdout } = await run("powershell", ["-NoProfile", "-Command", script], { maxBuffer: 1 << 20 });
  return JSON.parse(stdout.trim());
}

async function settledMemory(dir) {
  await sleep(4000);
  const samples = [];
  for (let i = 0; i < 3; i++) {
    samples.push(await sampleMemory(dir));
    await sleep(1000);
  }
  const pick = (key) => median(samples.map((s) => s[key]));
  return { privateBytes: pick("privateBytes"), workingSetBytes: pick("workingSetBytes"), processCount: Math.max(...samples.map((s) => s.count)) };
}

async function runOnce(server, editor, scenario) {
  server.log.length = 0;
  const instance = await launchEdge();
  try {
    const cdp = await Cdp.connect(`ws://127.0.0.1:${instance.port}${instance.wsPath}`);
    const { targetInfos } = await cdp.send("Target.getTargets");
    const page = targetInfos.find((t) => t.type === "page");
    const { sessionId } = await cdp.send("Target.attachToTarget", { targetId: page.targetId, flatten: true });
    await cdp.send("Page.enable", {}, sessionId);
    await cdp.send("Page.navigate", { url: `http://127.0.0.1:${server.port}/bench-${editor}.html?scenario=${scenario}` }, sessionId);

    const started = Date.now();
    let outcome = null;
    while (Date.now() - started < TIMEOUT_MS) {
      const reply = await cdp.send("Runtime.evaluate", { expression: "JSON.stringify(window.__bench ?? null)", returnByValue: true }, sessionId);
      if (reply.result?.value && reply.result.value !== "null") {
        outcome = JSON.parse(reply.result.value);
        break;
      }
      await sleep(250);
    }
    const memory = await settledMemory(instance.dir);
    // Checked after memory is sampled, because reading a 20 MB document back is itself costly.
    let verified = null;
    if (outcome && !outcome.error) {
      const reply = await cdp.send("Runtime.evaluate", { expression: "JSON.stringify(window.__verify ? window.__verify() : null)", returnByValue: true }, sessionId);
      verified = reply.result?.value ? JSON.parse(reply.result.value) : null;
    }
    cdp.close();
    const loadedBytes = server.log.filter((r) => r.status === 200 && !r.path.startsWith("/scenario/")).reduce((sum, r) => sum + r.bytes, 0);
    const wrong = verified ? verified.filter((row) => !row.equal).map((row) => row.name) : [];
    const error = outcome
      ? outcome.error ?? (verified === null ? "the page could not verify what the editor held" : wrong.length ? `the editor did not hold the full text of: ${wrong.join(", ")}` : null)
      : `no result within ${TIMEOUT_MS / 1000} seconds`;
    return {
      failed: error !== null,
      error,
      privateBytes: memory.privateBytes,
      workingSetBytes: memory.workingSetBytes,
      processCount: memory.processCount,
      jsHeapBytes: outcome?.jsHeapBytes ?? null,
      readyMs: outcome ? Math.round(outcome.readyMs) : null,
      loadedBytes,
      files: outcome?.files ?? [],
      fullTextShown: verified ? wrong.length === 0 : null
    };
  } finally {
    await stopEdge(instance);
  }
}

async function blankBaseline() {
  const values = [];
  for (let i = 0; i < runs; i++) {
    const instance = await launchEdge();
    try {
      values.push((await settledMemory(instance.dir)).privateBytes);
    } finally {
      await stopEdge(instance);
    }
  }
  return values;
}

async function main() {
  await readdir(path.join(here, "dist")).catch(() => {
    throw new Error("dist/ is missing: build the pages first (see the usage line at the top of this file)");
  });
  const server = await startServer();
  const started = Date.now();
  const collected = Object.fromEntries(editors.map((e) => [e, Object.fromEntries(scenarios.map((s) => [s, []]))]));

  console.log("measuring a blank browser for the baseline");
  const baselineBlankRuns = await blankBaseline();
  const baselineBlankPageBytes = median(baselineBlankRuns);

  for (let r = 0; r < runs; r++) {
    for (const scenario of scenarios) {
      const order = r % 2 === 0 ? editors : [...editors].reverse();
      for (const editor of order) {
        const result = await runOnce(server, editor, scenario);
        result.position = order.indexOf(editor) + 1; // 1 = this editor ran first in its pair
        collected[editor][scenario].push(result);
        console.log(
          `run ${r + 1}/${runs} ${editor.padEnd(10)} ${scenario.padEnd(10)} ${result.failed ? "FAILED " + result.error : ""} ` +
            `private ${(result.privateBytes / 1048576).toFixed(0)} MB, ready ${result.readyMs} ms, ${result.processCount} processes`
        );
      }
    }
  }
  await server.close();

  const out = {
    measuredAt: new Date().toISOString(),
    elapsedSeconds: Math.round((Date.now() - started) / 1000),
    machine: {
      os: `${os.type()} ${os.release()}`,
      cpu: os.cpus()[0]?.model ?? "unknown",
      logicalCpus: os.cpus().length,
      totalMemoryBytes: os.totalmem(),
      edge: (await run("powershell", ["-NoProfile", "-Command", `(Get-Item '${EDGE}').VersionInfo.ProductVersion`])).stdout.trim()
    },
    method:
      "Fresh headless Microsoft Edge per run with an empty profile; page navigated over the DevTools protocol; memory is the summed private working set of every process of that instance, median of 3 samples taken 4 to 6 seconds after the page reported done; editors alternate order each run.",
    baselineBlankPageBytes,
    baselineBlankRuns,
    columns: {
      medianPrivateBytes: "summed private working set of the whole browser instance, medians of runs",
      medianOpenMs: "milliseconds from the start of page load until the last file is shown; includes loading the editor code, fetching the file and mounting",
      medianLoadedBytes: "bytes the page requested from the local server, including worker scripts and language chunks",
      bundleBytes: "medianLoadedBytes of the tabs scenario"
    },
    editors: {}
  };
  for (const editor of editors) {
    const byScenario = {};
    for (const scenario of scenarios) {
      const runList = collected[editor][scenario];
      const failedRuns = runList.filter((x) => x.failed).length;
      const ok = runList.filter((x) => !x.failed);
      byScenario[scenario] = {
        failed: failedRuns * 2 > runList.length,
        failedRuns,
        runs: runList,
        medianPrivateBytes: Math.round(median(runList.map((x) => x.privateBytes))),
        medianWorkingSetBytes: Math.round(median(runList.map((x) => x.workingSetBytes))),
        medianOpenMs: Math.round(median(ok.map((x) => x.readyMs))),
        medianLoadedBytes: Math.round(median(runList.map((x) => x.loadedBytes)))
      };
    }
    out.editors[editor] = { bundleBytes: byScenario.tabs?.medianLoadedBytes ?? 0, scenarios: byScenario };
  }
  if (editors.length === 2 && scenarios.length === allScenarios.length) out.winner = decide(out);
  await writeFile(outPath, JSON.stringify(out, null, 2) + "\n");
  console.log(`wrote ${outPath}${out.winner ? `; winner by the decision rule: ${out.winner}` : ""}`);
}

main().catch((error) => {
  console.error(error);
  process.exit(1);
});
