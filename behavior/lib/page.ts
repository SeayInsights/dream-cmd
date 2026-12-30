// What a scenario does to the window and what it takes from it. The page is instrumented (a log of the Tauri commands
// it calls, a stilled stylesheet so a blinking caret or a transition cannot change a screenshot, a fixed viewport), and
// each snapshot records the evidence kinds the inventory asks for.
import { createHash } from "node:crypto";
import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";
import type { Cdp } from "./cdp.ts";
import { until } from "./wait.ts";
import type { Mask, Recorder } from "./evidence.ts";
import type { Evidence } from "../inventory.ts";

export const VIEWPORT = { width: 1280, height: 800 };

/**
 * Runs in the page before its own scripts. It wraps `window.fetch` to log every Tauri command the page sends (the IPC goes
 * to http://ipc.localhost/<command>) and what came back, and adds a stylesheet that stops animations, transitions and the
 * text caret. Safe to run twice. The Tauri bridge itself (`__TAURI_INTERNALS__.invoke`) cannot be wrapped: it is sealed
 * (non-writable, non-configurable), which is why this watches the transport and not the bridge.
 */
export const INSTRUMENT_SCRIPT = `(() => {
  if (window.__behavior) return;
  const log = [];
  const state = { calls: log, pending: 0, bridge: false };
  window.__behavior = state;
  const safe = (value) => {
    try {
      const text = JSON.stringify(value === undefined ? null : value);
      return text.length > 4000 ? { truncated: true, length: text.length, head: text.slice(0, 4000) } : JSON.parse(text);
    } catch { return { unserializable: true }; }
  };
  const parse = (text) => { try { return safe(JSON.parse(text)); } catch { return safe(text.length > 4000 ? text.slice(0, 4000) : text); } };
  const argsOf = (init) => {
    const body = init && init.body;
    if (body === undefined || body === null) return null;
    if (typeof body === "string") return parse(body);
    if (body.byteLength !== undefined) return { binaryBytes: body.byteLength };
    return { unreadableBody: true };
  };
  const original = window.fetch;
  const wrapped = function (input, init) {
    const url = typeof input === "string" ? input : (input && input.url) || String(input);
    const match = /^(?:https?:\\/\\/ipc\\.localhost|ipc:\\/\\/localhost)\\/([^?]*)/.exec(url);
    if (!match) return original.apply(this, arguments);
    const entry = { command: decodeURIComponent(match[1]), args: argsOf(init) };
    log.push(entry);
    state.pending += 1;
    return original.apply(this, arguments).then(
      async (response) => {
        entry.ok = response.ok;
        try { entry.result = parse(await response.clone().text()); } catch { entry.result = { unreadable: true }; }
        state.pending -= 1;
        return response;
      },
      (error) => {
        entry.ok = false;
        entry.error = String((error && error.message) || error).slice(0, 500);
        state.pending -= 1;
        throw error;
      }
    );
  };
  window.fetch = wrapped;
  state.bridge = window.fetch === wrapped;
  const still = () => {
    if (document.getElementById("behavior-still")) return;
    const style = document.createElement("style");
    style.id = "behavior-still";
    style.textContent = "*,*::before,*::after{animation:none!important;transition:none!important;caret-color:transparent!important;scroll-behavior:auto!important}";
    (document.head || document.documentElement).appendChild(style);
  };
  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", still); else still();
})()`;

export interface ConsoleEntry {
  level: string;
  text: string;
}

export interface ConsoleCollector {
  /** What the page logged or threw since the last drain. */
  drain(): ConsoleEntry[];
}

/** Starts collecting console output and uncaught exceptions. Timestamps are not kept: they differ every run. */
export function collectConsole(cdp: Cdp): ConsoleCollector {
  let entries: ConsoleEntry[] = [];
  cdp.on("Runtime.consoleAPICalled", (params) => {
    const p = params as { type?: string; args?: Array<{ value?: unknown; description?: string; type?: string }> };
    const text = (p.args ?? []).map((a) => (a.value !== undefined ? String(a.value) : (a.description ?? a.type ?? ""))).join(" ");
    entries.push({ level: p.type ?? "log", text });
  });
  cdp.on("Runtime.exceptionThrown", (params) => {
    const d = (params as { exceptionDetails?: { text?: string; exception?: { description?: string } } }).exceptionDetails;
    entries.push({ level: "exception", text: d?.exception?.description ?? d?.text ?? "an exception with no description" });
  });
  cdp.on("Log.entryAdded", (params) => {
    const e = (params as { entry?: { level?: string; text?: string; source?: string } }).entry;
    if (e) entries.push({ level: `log:${e.source ?? "?"}:${e.level ?? "?"}`, text: e.text ?? "" });
  });
  return {
    drain() {
      const out = entries;
      entries = [];
      return out;
    }
  };
}

/** Turns on the domains the evidence needs, sets the viewport, and instruments this page and every later one. */
export async function installInstruments(cdp: Cdp): Promise<ConsoleCollector> {
  const collector = collectConsole(cdp);
  for (const domain of ["Page.enable", "Runtime.enable", "Log.enable", "Accessibility.enable"]) await cdp.send(domain);
  await cdp.send("Emulation.setDeviceMetricsOverride", { ...VIEWPORT, deviceScaleFactor: 1, mobile: false });
  await cdp.send("Page.addScriptToEvaluateOnNewDocument", { source: INSTRUMENT_SCRIPT });
  await cdp.evaluate(INSTRUMENT_SCRIPT);
  return collector;
}

export interface RawCall {
  command: string;
  args?: unknown;
  ok?: boolean;
  result?: unknown;
  error?: string;
}

/**
 * The commands the page called, in a form two runs can be compared in. The event plugin's listen/unlisten calls are left
 * out (their arguments are numbers the page makes up each run). The rest is sorted, because two commands sent together
 * may finish in either order and the order is not a behavior.
 */
export function normalizeCalls(raw: RawCall[]): RawCall[] {
  return raw
    .filter((call) => !call.command.startsWith("plugin:event|"))
    .map((call) => ({ ...call }))
    .sort((a, b) => {
      const ka = `${a.command}\u0000${JSON.stringify(a.args ?? null)}`;
      const kb = `${b.command}\u0000${JSON.stringify(b.args ?? null)}`;
      return ka < kb ? -1 : ka > kb ? 1 : 0;
    });
}

/**
 * The commands the page has called since the log was last emptied. Waits for answers still on their way, so a call is
 * recorded with its result and not half-finished. `drain` empties the log; peeking leaves it.
 */
export async function readCalls(cdp: Cdp, options: { drain: boolean }): Promise<RawCall[]> {
  const bridge = await cdp.evaluate<boolean | null>("window.__behavior ? window.__behavior.bridge : null");
  if (bridge === null) throw new Error("the page was not instrumented: window.__behavior is missing");
  await until("the page's commands to be answered", () => cdp.evaluate<boolean>("window.__behavior.pending === 0"), { timeoutMs: 10_000, intervalMs: 50 });
  const calls = await cdp.evaluate<RawCall[]>(options.drain ? "window.__behavior.calls.splice(0)" : "window.__behavior.calls.slice()");
  return normalizeCalls(calls);
}

export const drainCalls = (cdp: Cdp) => readCalls(cdp, { drain: true });

interface AxNode {
  nodeId: string;
  ignored?: boolean;
  role?: { value?: string };
  name?: { value?: string };
  value?: { value?: unknown };
  parentId?: string;
  childIds?: string[];
  backendDOMNodeId?: number;
}

const SKIPPED_ROLES = new Set(["generic", "none", "presentation", "StaticText", "InlineTextBox", "LineBreak", "RootWebArea"]);

/**
 * The accessibility tree as an outline: one line per node a person using a screen reader would meet, indented by how
 * many such nodes contain it. Text nodes are left out (the page text is recorded beside it). With `scopeBackendNodeId`
 * only the subtree of that DOM element is listed, so a panel can be recorded without the rest of the window; if the
 * element has no node in the tree it throws, because an empty outline would look like a panel with nothing in it.
 */
export function compactAxTree(nodes: AxNode[], scopeBackendNodeId?: number): string[] {
  const byId = new Map(nodes.map((n) => [n.nodeId, n]));
  const lines: string[] = [];
  const visit = (node: AxNode, depth: number) => {
    const role = node.role?.value ?? "";
    const kept = !node.ignored && role !== "" && !SKIPPED_ROLES.has(role);
    if (kept) {
      const name = node.name?.value ? ` "${node.name.value}"` : "";
      const value = node.value?.value !== undefined && node.value.value !== "" ? ` = "${String(node.value.value)}"` : "";
      lines.push(`${"  ".repeat(depth)}${role}${name}${value}`);
    }
    for (const id of node.childIds ?? []) {
      const child = byId.get(id);
      if (child) visit(child, kept ? depth + 1 : depth);
    }
  };
  // A root is a node nobody lists as a child. (Not "a node with no parentId": the answer is read from the child lists the
  // outline walks, so a node is visited once, from the one place that contains it.)
  if (scopeBackendNodeId !== undefined) {
    const scoped = nodes.find((n) => n.backendDOMNodeId === scopeBackendNodeId);
    if (!scoped) throw new Error(`the scope element (backend node ${scopeBackendNodeId}) has no node in the accessibility tree`);
    visit(scoped, 0);
    return lines;
  }
  const listedAsChild = new Set(nodes.flatMap((n) => n.childIds ?? []));
  for (const node of nodes) {
    if (!listedAsChild.has(node.nodeId)) visit(node, 0);
  }
  return lines;
}

/**
 * Values the app makes up fresh on every run, found by comparing repeated runs of one build (2026-12-15). Only the made-up
 * part is masked: a file version keeps its size and its content hash, which are the app's behavior.
 */
export const VOLATILE_MASKS: Mask[] = [
  [/__CHANNEL__:\d+/, "__CHANNEL__:<id>"],
  [/callback id \d+/, "callback id <id>"],
  [/\b(\d+)-\d{15,}-([0-9a-f]{8,})\b/, "$1-<mtime>-$2"]
];

/** Masks for a folder that differs every run: the path as the app may show it (plain, verbatim, slashes, JSON-escaped). */
export function pathMasks(path: string, label: string): Mask[] {
  const verbatim = `\\\\?\\${path}`;
  const forms = new Set<string>();
  for (const form of [verbatim, path]) {
    forms.add(form);
    forms.add(JSON.stringify(form).slice(1, -1));
    forms.add(form.replaceAll("\\", "/"));
  }
  return [...forms].sort((a, b) => b.length - a.length).map((form): Mask => [form, label]);
}

export interface DirListing {
  exists: boolean;
  files: Array<{ path: string; bytes: number; sha256: string | null }>;
}

/**
 * A folder as a list of files with sizes and hashes (small files only), sorted, with forward slashes. `hashed` says which
 * paths get a hash: a database the app opens differs from run to run in bytes nobody chose, so only the files whose
 * content is the app's behavior (the audit log, the gate's rules) are hashed and the rest are listed by size.
 */
export function listDir(dir: string, hashed: (relativePath: string) => boolean = () => true): DirListing {
  if (!existsSync(dir)) return { exists: false, files: [] };
  const files: DirListing["files"] = [];
  const walk = (current: string, prefix: string) => {
    for (const name of readdirSync(current)) {
      const path = join(current, name);
      const relative = prefix === "" ? name : `${prefix}/${name}`;
      const info = statSync(path);
      if (info.isDirectory()) walk(path, relative);
      else {
        const hash = info.size <= 1024 * 1024 && hashed(relative);
        files.push({ path: relative, bytes: info.size, sha256: hash ? createHash("sha256").update(readFileSync(path)).digest("hex") : null });
      }
    }
  };
  walk(dir, "");
  files.sort((a, b) => (a.path < b.path ? -1 : a.path > b.path ? 1 : 0));
  return { exists: true, files };
}

// ---- driving the page ----------------------------------------------------------------------------------------

const q = (text: string) => JSON.stringify(text);
/** A button by what a person sees or hears: its visible text, or its accessible name for the icon buttons that have none. */
export const button = (name: string) => `[...document.querySelectorAll("button")].find((b) => b.textContent.trim() === ${q(name)} || b.getAttribute("aria-label") === ${q(name)})`;
export const tab = (name: string) => `[...document.querySelectorAll('[role=tab]')].find((b) => b.textContent.trim() === ${q(name)} || b.getAttribute("aria-label") === ${q(name)})`;
export const treeItem = (name: string) => `[...document.querySelectorAll('[role=treeitem]')].find((e) => e.getAttribute("data-name") === ${q(name)})`;

/** Clicks the element the expression finds. Throws if there is none, so a missing button is an error and not a silent skip. */
export async function click(cdp: Cdp, expression: string): Promise<void> {
  await cdp.evaluate(`(() => { const el = (${expression}); if (!el) throw new Error("nothing to click: " + ${q(expression.slice(0, 120))}); el.click(); return true; })()`);
}

/** Opens a panel that the top bar has no button for, as a person would: Ctrl+K, then the command's name. A palette command opens a panel and never closes it, so asking twice is safe. */
export async function openPanel(cdp: Cdp, name: string): Promise<void> {
  await cdp.evaluate(`window.dispatchEvent(new KeyboardEvent("keydown", { key: "k", ctrlKey: true, bubbles: true }))`);
  const row = `[...document.querySelectorAll(".cp-row")].find((r) => r.querySelector(".cp-label")?.textContent === ${q(name)})`;
  for (let look = 0; look < 30 && !(await cdp.evaluate<boolean>(`!!(${row})`)); look++) await new Promise((r) => setTimeout(r, 100));
  await click(cdp, row);
}

/** The first-run dialog covers the page on a fresh data folder; press its own button, as a person would, so the scenario can reach what is behind it. */
export async function dismissFirstRun(cdp: Cdp): Promise<void> {
  // the dialog is drawn with the shell, so a few short looks are enough to know there is none
  for (let look = 0; look < 3; look++) {
    const pressed = await cdp.evaluate<boolean>(`(() => { const b = document.querySelector(".onboarding-backdrop .ob-primary"); if (!b) return false; b.click(); return true; })()`);
    if (pressed) {
      for (let wait = 0; wait < 50 && (await cdp.evaluate<boolean>(`!!document.querySelector(".onboarding-backdrop")`)); wait++) await new Promise((r) => setTimeout(r, 100));
      return;
    }
    await new Promise((r) => setTimeout(r, 200));
  }
}

/** Types into a React-controlled input the way the page sees a person do it. */
export async function setInput(cdp: Cdp, selector: string, value: string): Promise<void> {
  await cdp.evaluate(`(() => {
    const el = document.querySelector(${q(selector)});
    if (!el) throw new Error("no input: " + ${q(selector)});
    el.focus();
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set.call(el, ${q(value)});
    el.dispatchEvent(new Event("input", { bubbles: true }));
    return true;
  })()`);
}

export const pageText = (cdp: Cdp, selector = "body") =>
  cdp.evaluate<string>(`(document.querySelector(${q(selector)}) || {}).innerText ?? ""`);

/** The element's box in the page, or an error if the selector finds nothing (a missing panel must not read as an empty one). */
async function boxOf(cdp: Cdp, selector: string): Promise<{ x: number; y: number; width: number; height: number }> {
  const box = await cdp.evaluate<{ x: number; y: number; width: number; height: number } | null>(
    `(() => { const el = document.querySelector(${q(selector)}); if (!el) return null; const r = el.getBoundingClientRect(); return { x: r.x, y: r.y, width: r.width, height: r.height }; })()`
  );
  if (!box || box.width === 0 || box.height === 0) throw new Error(`nothing to record: ${selector} is not on screen`);
  return box;
}

/** The DOM element's backend node id, for scoping the accessibility tree to it. */
async function backendNodeOf(cdp: Cdp, selector: string): Promise<number> {
  const doc = await cdp.send<{ root: { nodeId: number } }>("DOM.getDocument", { depth: 0 });
  const found = await cdp.send<{ nodeId: number }>("DOM.querySelector", { nodeId: doc.root.nodeId, selector });
  if (!found.nodeId) throw new Error(`nothing to record: ${selector} is not in the page`);
  const described = await cdp.send<{ node: { backendNodeId: number } }>("DOM.describeNode", { nodeId: found.nodeId });
  return described.node.backendNodeId;
}

/**
 * Records the screenshot, text and accessibility outline of ONE element (`scope`), and the console and calls since the
 * last time. The scope matters: the window also shows data read live from Dream Studio's database (counts, times) that
 * is different every run, and a record of the whole window could never be reproduced.
 */
export async function capturePage(
  cdp: Cdp,
  rec: Recorder,
  scenario: string,
  label: string,
  kinds: readonly Evidence[],
  scope: string,
  console: ConsoleCollector
): Promise<void> {
  if (kinds.includes("screenshot")) {
    // which element has keyboard focus depends on timing the scenario did not choose (a focus ring came and went between
    // runs), so nothing has it when the picture is taken
    await cdp.evaluate(`(document.activeElement && document.activeElement.blur && document.activeElement.blur(), true)`);
    const box = await boxOf(cdp, scope);
    const shot = await cdp.send<{ data: string }>("Page.captureScreenshot", { format: "png", clip: { ...box, scale: 1 } });
    rec.record(scenario, `${label}-shot`, "screenshot", Buffer.from(shot.data, "base64"));
  }
  if (kinds.includes("text")) {
    await boxOf(cdp, scope);
    rec.record(scenario, `${label}-text`, "text", await pageText(cdp, scope));
  }
  if (kinds.includes("a11y")) {
    const backend = await backendNodeOf(cdp, scope);
    const tree = await cdp.send<{ nodes: AxNode[] }>("Accessibility.getFullAXTree");
    rec.record(scenario, `${label}-a11y`, "a11y", compactAxTree(tree.nodes, backend));
  }
  if (kinds.includes("console")) rec.record(scenario, `${label}-console`, "console", console.drain());
  if (kinds.includes("calls")) rec.record(scenario, `${label}-calls`, "calls", await drainCalls(cdp));
}
