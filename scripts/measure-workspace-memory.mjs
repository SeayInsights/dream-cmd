// Launches the RELEASE app, drives the real window to a few realistic states over the WebView2 debugging port, and
// measures all of Dream Command's processes at each one with scripts/measure-memory.mjs. For the ADR 0002 budget.
//
//   npx tauri build --no-bundle
//   node scripts/measure-workspace-memory.mjs --project <folder to open> --out <directory> [--exe <path>] [--settle 15] [--samples 5] [--interval 5] [--mode full|launch-only]
//
// In the default mode the app is started with the WebView2 remote debugging port open (the window is driven over it),
// and a DevTools session stays attached for the whole run: that is part of what is measured. `--mode launch-only`
// starts the app WITHOUT the port, drives nothing, and measures only the launched state, for comparison with the full runs' launched state. It is not a controlled comparison: it waits until the app's tree has a WebView2 renderer (the launches recorded in ADR 0002 waited a fixed 10 seconds), where the full runs wait for the window to appear and a DevTools session to attach, then settle.
//
// States, in order, each measured after a settle period with nothing being done:
//   launched        the app just started, no panel opened
//   project-open    Files opened on the folder, three files open in the editor
//   changes         the Changes tab shown (git status of the folder, a watcher running)
//   terminal        the Terminal tab shown, a shell started and used once
//   panel-closed    the panel closed again (the workspace is kept, hidden: its editor, watcher and shell stay alive)
//
// The app is started and stopped by this script. Windows only. The window is driven through the page's own buttons, so
// this stops working if their labels change; the layout checks in scripts of the work order's evidence are the model.
import { spawn, spawnSync } from "node:child_process";
import { collectProcesses } from "../src/tools/collectProcesses.ts";
import { selectTree, summarize, webViewMissing } from "../src/tools/memoryMeasure.ts";
import { existsSync, mkdirSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";

const args = new Map();
const argv = process.argv.slice(2);
for (let i = 0; i < argv.length; i += 2) args.set(argv[i].replace(/^--/, ""), argv[i + 1]);
const usage = (m) => {
  console.error(m ?? "");
  console.error("usage: node scripts/measure-workspace-memory.mjs --project <folder> --out <directory> [--exe path] [--settle S] [--samples N] [--interval S]");
  process.exit(2);
};
if (!args.get("project") || !args.get("out")) usage("--project and --out are required");
const mode = args.get("mode") ?? "full";
if (mode !== "full" && mode !== "launch-only") usage("--mode must be full or launch-only");
const project = resolve(args.get("project"));
const out = resolve(args.get("out"));
const exe = resolve(args.get("exe") ?? "src-tauri/target/release/dream-command.exe");
const settle = Number(args.get("settle") ?? 15);
const samples = String(args.get("samples") ?? 5);
const interval = String(args.get("interval") ?? 5);
if (!existsSync(project)) usage(`no such folder: ${project}`);
if (!existsSync(exe)) usage(`no such executable: ${exe} (build it: npx tauri build --no-bundle)`);
mkdirSync(out, { recursive: true });

const log = (...a) => console.log(new Date().toISOString().slice(11, 19), ...a);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// --- the app
const env = { ...process.env };
if (mode === "full") env.WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = "--remote-debugging-port=9222";
else delete env.WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS;
const app = spawn(exe, [], { env, stdio: "ignore", detached: false });
const stopApp = () => spawnSync("taskkill", ["/T", "/F", "/PID", String(app.pid)], { stdio: "ignore" });
process.on("exit", stopApp);
log(`started ${exe} as pid ${app.pid}`);

// --- the window, over CDP
let ws, nextId = 1;
const pending = new Map();
async function connect() {
  const pages = await (await fetch("http://127.0.0.1:9222/json")).json();
  const page = pages.find((p) => p.type === "page" && !p.url.startsWith("devtools"));
  if (!page) throw new Error("no page yet");
  ws = new WebSocket(page.webSocketDebuggerUrl);
  await new Promise((res, rej) => { ws.onopen = res; ws.onerror = rej; });
  ws.onmessage = (m) => { const d = JSON.parse(m.data); if (d.id && pending.has(d.id)) { pending.get(d.id)(d); pending.delete(d.id); } };
}
const send = (method, params = {}) => new Promise((res) => { const id = nextId++; pending.set(id, res); ws.send(JSON.stringify({ id, method, params })); });
async function ev(expression) {
  const r = await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
  if (r.result?.exceptionDetails) throw new Error(JSON.stringify(r.result.exceptionDetails).slice(0, 300));
  return r.result?.result?.value;
}
async function until(what, fn, ms = 30000) {
  const end = Date.now() + ms;
  for (;;) { try { const v = await fn(); if (v) return v; } catch {} if (Date.now() > end) throw new Error("timed out: " + what); await sleep(200); }
}
const button = (name) => `[...document.querySelectorAll("button")].find((b) => b.textContent.trim() === ${JSON.stringify(name)})`;
const tab = (name) => `[...document.querySelectorAll('[role=tab]')].find((b) => b.textContent.trim() === ${JSON.stringify(name)})`;
const treeItem = (name) => `[...document.querySelectorAll('[role=treeitem]')].find((e) => e.getAttribute("data-name") === ${JSON.stringify(name)})`;
const click = (expr) => ev(`(${expr}).click(), true`);

// --- the measurement
const results = [];
function measure(label) {
  log(`settling ${settle}s, then measuring: ${label}`);
  const file = join(out, `${label}.json`);
  const run = spawnSync(process.execPath, ["scripts/measure-memory.mjs", "--pid", String(app.pid), "--label", label, "--samples", samples, "--interval", interval, "--expect-webview", "true", "--out", file], { encoding: "utf8" });
  writeFileSync(join(out, `${label}.txt`), run.stdout + (run.stderr ? `\n[stderr]\n${run.stderr}` : ""));
  console.log(run.stdout);
  if (run.status !== 0 && run.status !== 3) throw new Error(`measurement failed for ${label}: ${run.stderr}`);
  results.push({ label, exit: run.status });
}

try {
  if (mode === "launch-only") {
    // without the port the window cannot be seen, so wait until the app's tree has a WebView2 browser and a renderer
    // (the three no-port launches recorded in ADR 0002 waited a fixed 10 seconds instead), then settle
    for (const end = Date.now() + 90000; ; await sleep(1000)) {
      if (!webViewMissing(summarize(selectTree(collectProcesses(), app.pid).members, app.pid))) break;
      if (Date.now() > end) throw new Error("the app's WebView2 never started");
    }
    await sleep(settle * 1000);
    measure("1-launched-no-debug-port");
    writeFileSync(join(out, "summary.json"), JSON.stringify({ mode, exe, settleSeconds: settle, samples: Number(samples), intervalSeconds: Number(interval), results }, null, 2));
    log(`done; reports in ${out}`);
    process.exit(process.exitCode ?? 0);
  }
  await until("the window", async () => { await connect(); return await ev("!!document.querySelector('.app-shell')"); }, 120000);
  await send("Runtime.enable");
  await ev(`localStorage.removeItem("dream-command.workspace-root"), true`);

  await sleep(settle * 1000);
  measure("1-launched");

  await click(button("Files"));
  await until("the workspace", async () => ev(`!!document.querySelector(".workspace-panel")`));
  await ev(`(() => { const el = document.querySelector('input[aria-label="Folder"]'); el.focus(); Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set.call(el, ${JSON.stringify(project)}); el.dispatchEvent(new Event("input", { bubbles: true })); return true; })()`);
  await click(button("Open"));
  await until("the tree", async () => ev(`document.querySelectorAll('[role=treeitem]').length >= 3`));
  await click(treeItem("package.json"));
  await click(treeItem("README.md"));
  await click(treeItem("src"));
  await until("src expanded", async () => ev(`!!(${treeItem("App.tsx")})`));
  await click(treeItem("App.tsx"));
  await until("three tabs", async () => ev(`document.querySelectorAll('.ed-tabs [role=tab]').length >= 3`));
  await sleep(settle * 1000);
  measure("2-project-open");

  await click(tab("Changes"));
  await until("changes", async () => ev(`!!document.querySelector(".workspace-panel [role=tabpanel]:not([hidden]) *")`));
  await sleep(settle * 1000);
  measure("3-changes");

  await click(tab("Terminal"));
  await until("xterm", async () => ev(`!!document.querySelector(".xterm")`));
  await sleep(3000);
  await ev(`document.querySelector(".xterm-helper-textarea").focus(), true`);
  await send("Input.insertText", { text: "echo measured" });
  await send("Input.dispatchKeyEvent", { type: "keyDown", key: "Enter", code: "Enter", windowsVirtualKeyCode: 13, text: "\r" });
  await send("Input.dispatchKeyEvent", { type: "keyUp", key: "Enter", code: "Enter", windowsVirtualKeyCode: 13 });
  await sleep(settle * 1000);
  measure("4-terminal");

  await click(button("Files"));
  await sleep(settle * 1000);
  measure("5-panel-closed");

  writeFileSync(join(out, "summary.json"), JSON.stringify({ exe, project, settleSeconds: settle, samples: Number(samples), intervalSeconds: Number(interval), results }, null, 2));
  log(`done; reports in ${out}`);
} catch (error) {
  console.error(error instanceof Error ? error.message : String(error));
  process.exitCode = 1;
} finally {
  stopApp();
}
