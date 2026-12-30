// The three scenario bodies, run against a scripted stand-in for the page. The stand-in is a small state machine: it shows
// what the app would show only after the steps that make it show it (a folder typed and Open pressed before there is a
// tree, Refresh pressed before the audit page re-reads the log, the editor focused before typing goes into it), and it
// judges the audit log from the files the scenario itself writes, with the real hash function. So a scenario that skips a
// step or writes the wrong fixture fails here, and each check is shown to be able to fail: an app that behaves differently
// makes that one check, and only that one, go red. The real app runs them in the BEHAVIOR_EXE test.
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { Evidence } from "./inventory.ts";
import type { Cdp } from "./lib/cdp.ts";
import { AUDIT_GENESIS, auditEntryHash } from "./lib/fixture.ts";
import type { RawCall } from "./lib/page.ts";
import { audit } from "./scenarios/audit.ts";
import { changes } from "./scenarios/changes.ts";
import { files } from "./scenarios/files.ts";
import type { Scenario, ScenarioContext } from "./scenarios/types.ts";

let scratch = "";
beforeEach(() => {
  scratch = mkdtempSync(join(tmpdir(), "behavior-scenarios-test-"));
});
afterEach(() => {
  rmSync(scratch, { recursive: true, force: true });
});

interface Seen {
  checks: Array<{ name: string; ok: boolean }>;
  captures: Array<{ label: string; scope: string; kinds: readonly Evidence[] }>;
  dataDirs: string[];
  memory: string[];
  clicks: string[];
  inserted: string[];
  fresh: number;
}

/** What the app answers to an expression, or undefined to fall through (anything a scenario waits for is simply there). */
type Answer = (expression: string, seen: Seen) => unknown;
interface App {
  evaluate: Answer;
  /** What a protocol command does in the app; by default typed text is taken in. */
  send?: (method: string, params: unknown, seen: Seen) => void;
}

async function play(scenario: Scenario, app: App | Answer, calls: RawCall[]): Promise<Seen> {
  const the: App = typeof app === "function" ? { evaluate: app } : app;
  const seen: Seen = { checks: [], captures: [], dataDirs: [], memory: [], clicks: [], inserted: [], fresh: 0 };
  const cdp: Cdp = {
    async send(method, params) {
      if (the.send) the.send(method, params, seen);
      else if (method === "Input.insertText") seen.inserted.push(String((params as { text: string }).text));
      return undefined as never;
    },
    async evaluate(expression) {
      // a scenario that never made a fresh page is talking to a page that has not been loaded
      if (seen.fresh === 0) throw new Error("the page was never made fresh");
      if (expression.includes("el.click()")) seen.clicks.push(expression);
      // these apps have no first-run dialog, so there is nothing to press and nothing to wait for
      if (expression.includes("onboarding-backdrop")) return false as never;
      // the bar's buttons are not pressed until a person presses them
      if (expression.includes('getAttribute("aria-pressed")')) return false as never;
      const found = the.evaluate(expression, seen);
      return (found === undefined ? true : found) as never;
    },
    on: () => () => undefined,
    malformedMessages: () => 0,
    close: () => undefined
  };
  const workDir = join(scratch, "work");
  const appDataDir = join(scratch, "appdata");
  // every run starts from nothing, as the runner makes it (it empties both before a run)
  rmSync(workDir, { recursive: true, force: true });
  rmSync(appDataDir, { recursive: true, force: true });
  mkdirSync(workDir, { recursive: true });
  mkdirSync(appDataDir, { recursive: true });
  const ctx: ScenarioContext = {
    id: scenario.id,
    cdp,
    rec: {} as never,
    console: { drain: () => [] },
    workDir,
    appDataDir,
    pid: 1,
    async freshPage() {
      seen.fresh += 1;
    },
    async capture(label, kinds, scope) {
      seen.captures.push({ label, kinds, scope });
    },
    async peekCalls() {
      return calls;
    },
    captureDataDir: (label) => void seen.dataDirs.push(label),
    captureMemory: (label) => void seen.memory.push(label),
    check: (name, ok) => void seen.checks.push({ name, ok })
  };
  await scenario.run(ctx);
  return seen;
}

const failed = (seen: Seen) => seen.checks.filter((c) => !c.ok).map((c) => c.name);
const everyKind = ["screenshot", "text", "a11y", "console", "calls"];
const call = (command: string, mention = ""): RawCall => ({ command, ok: true, args: { path: mention } });
const panelText = (expression: string, selector: string) => expression.includes(`document.querySelector(${JSON.stringify(selector)}) || {}`) && expression.includes("innerText");
const isClick = (expression: string, needle: string) => expression.includes("el.click()") && expression.includes(needle);

// ---- files -------------------------------------------------------------------------------------------------------
// Each of these plays three scenarios in a row against the stand-in, about 1 s each on a loaded Windows runner: the default 5 s limit was missed on CI three times on 2026-12-29 (the cause is the limit, not a wrong result).
vi.setConfig({ testTimeout: 30_000 });

describe("the files scenario", () => {
  const EDIT = "// edited by the behavior harness\n";
  const project = () => join(scratch, "work", "files-project", "src", "App.tsx");
  const TYPED = (e: string) => e.includes('aria-label=\\"Folder\\"') && e.includes("Object.getOwnPropertyDescriptor");

  /**
   * An app that lists the project once a folder was typed and Open pressed, expands a folder when it is clicked, opens a
   * file when it is clicked, takes typed text only into a focused editor, and writes it in front of the file on Save.
   */
  function app(over: { bar?: string[]; tree?: string[]; shown?: (disk: string) => string; save?: boolean; panel?: string; overwrite?: boolean } = {}): App {
    let filesTab = false;
    let typed = false;
    let opened = false;
    let expanded = false;
    let fileOpen = false;
    let focused = false;
    let saved = false;
    return {
      evaluate(expression, seen) {
        if (isClick(expression, '=== "Files"')) filesTab = true;
        if (TYPED(expression)) typed = filesTab;
        if (isClick(expression, '=== "Open"')) opened = typed;
        if (isClick(expression, '=== "src"')) {
          if (!opened) throw new Error("nothing to click: src");
          expanded = true;
        }
        if (isClick(expression, '=== "App.tsx"')) {
          if (!expanded) throw new Error("nothing to click: App.tsx");
          fileOpen = true;
        }
        if (expression.includes('.cm-content").focus()')) {
          if (!fileOpen) throw new Error("no editor to focus");
          focused = true;
        }
        if (expression.includes(".top-bar button") && expression.includes(".map(")) return over.bar ?? ["Files", "Sessions", "Tasks", "Workflows", "Agents", "Connections", "Approval gate", "More tools"];
        if (expression.includes('getAttribute("data-name"))') && expression.includes(".map(")) return opened ? (over.tree ?? ["README.md", "package.json", "src"]) : [];
        if (expression.trim() === 'document.querySelector(".cm-content").innerText') return fileOpen ? (over.shown ?? ((d) => d))(readFileSync(project(), "utf8")) : "";
        if (panelText(expression, ".workspace-panel")) return over.panel ?? "Files\nsrc";
        if (isClick(expression, '"Save"') && !saved) {
          // pressing Save writes what was typed in front of the file, or over it for an app that gets that wrong
          if (over.overwrite) writeFileSync(project(), seen.inserted.join(""));
          else if (seen.inserted.length > 0 && over.save !== false) writeFileSync(project(), seen.inserted.join("") + readFileSync(project(), "utf8"));
          saved = true;
        }
        return undefined;
      },
      send(method, params, seen) {
        if (method === "Input.insertText" && focused) seen.inserted.push(String((params as { text: string }).text));
      }
    };
  }
  /** The same app, except that it never hears about the expressions `skips` says it never receives. */
  const without = (skips: (e: string) => boolean, over: Parameters<typeof app>[0] = {}): App => {
    const inner = app(over);
    return { ...inner, evaluate: (e, s) => (skips(e) ? undefined : inner.evaluate(e, s)) };
  };
  const calls = [call("fs_list", "project"), call("fs_read", "src/App.tsx"), call("fs_write", "src/App.tsx")];

  it("passes all eight of its checks against an app that behaves as it expects, and records the five pictures of it in order", async () => {
    const seen = await play(files, app(), calls);
    expect(seen.checks).toHaveLength(8);
    expect(failed(seen)).toEqual([]);
    expect(seen.captures.map((c) => [c.label, c.scope])).toEqual([
      ["shell", ".top-bar"],
      ["tree", ".workspace-panel"],
      ["opened", ".workspace-panel"],
      ["edited", ".workspace-panel"],
      ["saved", ".workspace-panel"]
    ]);
    expect(seen.captures.every((c) => JSON.stringify(c.kinds) === JSON.stringify(everyKind))).toBe(true);
    expect(seen.dataDirs).toContain("end");
    expect(seen.memory).toEqual(["end"]);
    expect(seen.fresh).toBe(1);
  });

  it("types the edit it later looks for, and it is the text the fixture's file is checked against", async () => {
    const seen = await play(files, app(), calls);
    expect(seen.inserted).toEqual([EDIT]);
    expect(readFileSync(project(), "utf8").startsWith(EDIT)).toBe(true);
  });

  it("fails the top-bar check, and only it, when the bar offers something else", async () => {
    expect(failed(await play(files, app({ bar: ["Files", "Sessions", "Tasks", "Audit"] }), calls))).toEqual(["the top bar offers Files, Sessions, Tasks, Agents, Connections, the Approval gate and More tools, by name"]);
  });

  it("fails the tree check when an entry is missing or one too many is listed", async () => {
    expect(failed(await play(files, app({ tree: ["README.md", "src"] }), calls))).toEqual(["the tree lists README.md, package.json and src"]);
    expect(failed(await play(files, app({ tree: ["README.md", "package.json", "src", "extra"] }), calls))).toEqual(["the tree lists README.md, package.json and src"]);
  });

  it("fails the tree check when the tree has three entries and they are the wrong ones", async () => {
    expect(failed(await play(files, app({ tree: ["README.md", "other.txt", "more.txt"] }), calls))).toEqual(["the tree lists README.md, package.json and src"]);
    expect(failed(await play(files, app({ tree: ["x", "package.json", "src"] }), calls))).toEqual(["the tree lists README.md, package.json and src"]);
  });

  it("does not pass when the Files tab is never clicked: the folder cannot be typed", async () => {
    await expect(play(files, without((e) => isClick(e, '=== "Files"')), calls)).rejects.toThrow("nothing to click: src");
  });

  it("fails the editor check when the editor shows something other than the file on disk", async () => {
    expect(failed(await play(files, app({ shown: () => "something else" }), calls))).toEqual(["the editor shows the file as it is on disk"]);
  });

  it("fails the disk check when the app says it saved and wrote nothing", async () => {
    expect(failed(await play(files, app({ save: false }), calls))).toEqual(["the file on disk now has the edit and everything it had before"]);
  });

  it("fails the disk check when the app wrote the edit over the file instead of in front of it", async () => {
    expect(failed(await play(files, app({ overwrite: true }), calls))).toEqual(["the file on disk now has the edit and everything it had before"]);
  });

  it("fails each call check when the page did not make that call, or was not answered", async () => {
    expect(failed(await play(files, app(), [call("fs_read", "src/App.tsx"), call("fs_write", "src/App.tsx")]))).toEqual(["the page asked for the folder with fs_list and was answered"]);
    expect(failed(await play(files, app(), [call("fs_list"), call("fs_write", "src/App.tsx")]))).toEqual(["the page read the file with fs_read and was answered"]);
    expect(failed(await play(files, app(), [call("fs_list"), call("fs_read", "src/App.tsx")]))).toEqual(["the page wrote it with fs_write and was answered"]);
    expect(failed(await play(files, app(), [call("fs_list"), call("fs_read", "src/other.ts"), call("fs_write", "src/App.tsx")]))).toEqual(["the page read the file with fs_read and was answered"]);
    expect(failed(await play(files, app(), [call("fs_list"), call("fs_read", "src/App.tsx"), { command: "fs_write", ok: false, args: { path: "src/App.tsx" } }]))).toEqual(["the page wrote it with fs_write and was answered"]);
  }, 30_000); // five plays in a row: more than 5 s on a busy runner

  it("does not count a call that was never answered (no ok yet) as answered", async () => {
    expect(failed(await play(files, app(), [{ command: "fs_list" }, call("fs_read", "src/App.tsx"), call("fs_write", "src/App.tsx")]))).toEqual(["the page asked for the folder with fs_list and was answered"]);
    expect(failed(await play(files, app(), [call("fs_list"), { command: "fs_read", args: { path: "src/App.tsx" } }, call("fs_write", "src/App.tsx")]))).toEqual(["the page read the file with fs_read and was answered"]);
    expect(failed(await play(files, app(), [call("fs_list"), call("fs_read", "src/App.tsx"), { command: "fs_write", args: { path: "src/App.tsx" } }]))).toEqual(["the page wrote it with fs_write and was answered"]);
  });

  it("fails the editor check when the editor shows the file without its last line", async () => {
    expect(failed(await play(files, app({ shown: (d) => d.replace(/\}\s*$/, "") }), calls))).toEqual(["the editor shows the file as it is on disk"]);
  });

  it("fails the last check when the panel still says there are unsaved changes", async () => {
    expect(failed(await play(files, app({ panel: "Unsaved changes" }), calls))).toEqual(["the panel no longer says there are unsaved changes"]);
  });

  // The steps a person takes. Without one of them the app shows nothing to check, so the scenario cannot pass.
  it("does not pass when the folder is never typed: Open then has nothing to open and src is not there to click", async () => {
    await expect(play(files, without(TYPED), calls)).rejects.toThrow("nothing to click: src");
  });

  it("does not pass when Open is never pressed: there is no tree to click in", async () => {
    await expect(play(files, without((e) => isClick(e, '=== "Open"')), calls)).rejects.toThrow("nothing to click: src");
  });

  it("cannot reach a file inside src without expanding src", async () => {
    await expect(play(files, without((e) => isClick(e, '=== "src"')), calls)).rejects.toThrow("nothing to click: App.tsx");
  });

  it("does not pass when the file is never opened: the editor shows nothing", async () => {
    // the editor cannot be focused either, so the scenario stops at the first thing it needs from it
    const seen = await play(files, { ...without((e) => isClick(e, '=== "App.tsx"')), send: () => undefined }, calls).catch((error: Error) => error);
    expect(seen instanceof Error ? seen.message : failed(seen)).toEqual(expect.stringContaining("no editor to focus"));
  });

  it("does not pass when the editor is never focused: what is typed goes nowhere and nothing is saved", async () => {
    expect(failed(await play(files, without((e) => e.includes('.cm-content").focus()')), calls))).toContain("the file on disk now has the edit and everything it had before");
  });

  it("does not pass when Save is never pressed", async () => {
    expect(failed(await play(files, without((e) => isClick(e, '"Save"')), calls))).toContain("the file on disk now has the edit and everything it had before");
  });

  it("needs a fresh page before it asks the page anything", async () => {
    // the stand-in page refuses to answer before freshPage was called; a scenario that skips it stops at its first question
    const scenario: Scenario = { ...files, run: (ctx) => files.run({ ...ctx, freshPage: async () => undefined }) };
    await expect(play(scenario, app(), calls)).rejects.toThrow("the page was never made fresh");
  });
});

// ---- changes -----------------------------------------------------------------------------------------------------
describe("the changes scenario", () => {
  const root = () => join(scratch, "work", "changes-project");
  const TAB = (e: string) => isClick(e, "'[role=tab]'") && e.includes('"Changes"');

  /**
   * An app whose git panel is there once the Changes tab was clicked, shows a clean repository until a file is added from
   * outside, then the list, then the list and a diff once a file was clicked. `...Later` is what the panel says on every
   * read after the first one of that stage, so a check can be told apart from the wait that comes before it.
   */
  function app(over: { clean?: string; listedLater?: string; diffLater?: string } = {}): App {
    let typed = false;
    let opened = false;
    let changesTab = false;
    let listReads = 0;
    let diffReads = 0;
    return {
      evaluate(expression, seen) {
        if (expression.includes('aria-label=\\"Folder\\"') && expression.includes("Object.getOwnPropertyDescriptor")) typed = true;
        if (isClick(expression, '=== "Open"')) opened = typed;
        if (TAB(expression)) changesTab = opened;
        if (!panelText(expression, ".git-panel")) return undefined;
        if (!changesTab) return "";
        if (!existsSync(join(root(), "notes.txt"))) return over.clean ?? "main\nNo changes";
        const full = "main\nREADME.md\nnotes.txt";
        if (seen.clicks.some((c) => c.includes("button.git-file"))) return ++diffReads === 1 ? `${full}\n+Edited from outside the app.` : (over.diffLater ?? `${full}\n+Edited from outside the app.`);
        return ++listReads === 1 ? full : (over.listedLater ?? full);
      }
    };
  }
  const calls = [call("git_status"), call("git_watch"), call("git_diff")];

  it("passes all seven of its checks against an app that behaves as it expects, and records three pictures in order", async () => {
    const seen = await play(changes, app(), calls);
    expect(seen.checks).toHaveLength(7);
    expect(failed(seen)).toEqual([]);
    expect(seen.captures.map((c) => [c.label, c.scope])).toEqual([["clean", ".workspace-panel"], ["dirty", ".workspace-panel"], ["diff", ".workspace-panel"]]);
    expect(seen.captures.every((c) => JSON.stringify(c.kinds) === JSON.stringify(everyKind))).toBe(true);
    expect(seen.dataDirs).toEqual(["end"]);
    expect(seen.memory).toEqual(["end"]);
  });

  it("edits a file in the project and adds a note before it looks at the list, and presses nothing to refresh", async () => {
    const seen = await play(changes, app(), calls);
    expect(readFileSync(join(root(), "README.md"), "utf8")).toContain("Edited from outside the app.");
    expect(readFileSync(join(root(), "notes.txt"), "utf8")).toContain("added from outside the app");
    expect(seen.clicks.some((c) => c.includes("Refresh"))).toBe(false);
    // the only click on a changed file is the one that opens README.md's diff
    expect(seen.clicks.filter((c) => c.includes("button.git-file")).every((c) => c.includes("README.md"))).toBe(true);
  });

  it("fails the clean-repository check when the page does not say there are no changes", async () => {
    expect(failed(await play(changes, app({ clean: "main\nREADME.md" }), calls))).toEqual(["a clean repository says there are no changes"]);
  });

  it("fails the branch check when the branch is not main, master and maintenance included", async () => {
    expect(failed(await play(changes, app({ clean: "No changes\ndev" }), calls))).toEqual(["the branch is main"]);
    expect(failed(await play(changes, app({ clean: "No changes\nmaster" }), calls))).toEqual(["the branch is main"]);
  });

  it("does not count a call that was never answered (no ok yet) as answered", async () => {
    expect(failed(await play(changes, app(), [{ command: "git_status" }, call("git_watch"), call("git_diff")]))).toEqual(["the page asked for the status with git_status and was answered"]);
    expect(failed(await play(changes, app(), [call("git_status"), { command: "git_watch" }, call("git_diff")]))).toEqual(["the page started a watcher with git_watch"]);
    expect(failed(await play(changes, app(), [call("git_status"), call("git_watch"), { command: "git_diff" }]))).toEqual(["the page asked for the diff with git_diff and was answered"]);
  });

  it("fails the list check when the list lacks the new file, or lacks the modified file, or lacks both", async () => {
    const name = "the list shows the modified file and the new file without anything being pressed";
    expect(failed(await play(changes, app({ listedLater: "main\nREADME.md" }), calls))).toEqual([name]);
    expect(failed(await play(changes, app({ listedLater: "main\nnotes.txt" }), calls))).toEqual([name]);
    expect(failed(await play(changes, app({ listedLater: "main" }), calls))).toEqual([name]);
  });

  it("fails the diff check when, once the wait is over, the diff does not show the added line", async () => {
    expect(failed(await play(changes, app({ diffLater: "main\nREADME.md\nnotes.txt\n+something else" }), calls))).toEqual(["the diff shows the added line"]);
  });

  it("fails each call check when the page did not make the call, and when it was not answered", async () => {
    expect(failed(await play(changes, app(), [call("git_watch"), call("git_diff")]))).toEqual(["the page asked for the status with git_status and was answered"]);
    expect(failed(await play(changes, app(), [call("git_status"), call("git_diff")]))).toEqual(["the page started a watcher with git_watch"]);
    expect(failed(await play(changes, app(), [call("git_status"), call("git_watch")]))).toEqual(["the page asked for the diff with git_diff and was answered"]);
    expect(failed(await play(changes, app(), [{ command: "git_status", ok: false }, call("git_watch"), call("git_diff")]))).toEqual(["the page asked for the status with git_status and was answered"]);
    expect(failed(await play(changes, app(), [call("git_status"), { command: "git_watch", ok: false }, call("git_diff")]))).toEqual(["the page started a watcher with git_watch"]);
    expect(failed(await play(changes, app(), [call("git_status"), call("git_watch"), { command: "git_diff", ok: false }]))).toEqual(["the page asked for the diff with git_diff and was answered"]);
  }, 30_000); // six plays in a row: more than 5 s on a busy runner

  it("does not pass when the Changes tab is never clicked: the panel is not there to read", async () => {
    const inner = app();
    const skipTab: App = { evaluate: (e, s) => (TAB(e) ? undefined : inner.evaluate(e, s)) };
    // the clean check fails, and the wait for the list would never end: the scenario is stopped at the wait, as it would be
    const outcome = await Promise.race([
      play(changes, skipTab, calls).then((s) => failed(s)),
      new Promise<string[]>((resolve) => setTimeout(() => resolve(["stopped at the wait for the list"]), 1500))
    ]);
    expect(outcome.length).toBeGreaterThan(0);
  });

  // Without the folder typed, or without Open pressed, there is no project and so no Changes tab to show the panel: the
  // scenario stops at its first wait, which the stand-in cannot satisfy.
  const stopsAtAWait = (outcome: Promise<Seen>) =>
    Promise.race([outcome.then(() => "went on", () => "failed"), new Promise<string>((resolve) => setTimeout(() => resolve("stopped at a wait"), 1500))]);

  it("does not pass when the folder is never typed", async () => {
    const inner = app();
    const skip: App = { evaluate: (e, s) => (e.includes('aria-label=\\"Folder\\"') && e.includes("Object.getOwnPropertyDescriptor") ? undefined : inner.evaluate(e, s)) };
    expect(await stopsAtAWait(play(changes, skip, calls))).not.toBe("went on");
  });

  it("does not pass when Open is never pressed", async () => {
    const inner = app();
    const skip: App = { evaluate: (e, s) => (isClick(e, '=== "Open"') ? undefined : inner.evaluate(e, s)) };
    expect(await stopsAtAWait(play(changes, skip, calls))).not.toBe("went on");
  });

  it("needs a fresh page before it asks the page anything", async () => {
    const scenario: Scenario = { ...changes, run: (ctx) => changes.run({ ...ctx, freshPage: async () => undefined }) };
    await expect(play(scenario, app(), calls)).rejects.toThrow("the page was never made fresh");
  });
});

// ---- audit -------------------------------------------------------------------------------------------------------
describe("the audit scenario", () => {
  const logPath = () => join(scratch, "appdata", "audit", "audit.jsonl");
  interface Verdict {
    lines: number;
    brokenAt: number | null;
  }
  /** Reads the log the scenario wrote and says what an app that checks the chain would say about it. */
  function verdict(): Verdict | null {
    if (!existsSync(logPath())) return null;
    const lines = readFileSync(logPath(), "utf8").split("\n").filter(Boolean);
    let prev = AUDIT_GENESIS;
    for (let i = 0; i < lines.length; i++) {
      const r = JSON.parse(lines[i]!) as { seq: number; prev: string; hash: string; at: string; who: string; what: string; scope: string; decision: string | null; detail: string | null };
      if (r.seq !== i || r.prev !== prev || r.hash !== auditEntryHash(r.seq, r, prev)) return { lines: lines.length, brokenAt: i + 1 };
      prev = r.hash;
    }
    return { lines: lines.length, brokenAt: null };
  }

  interface Over {
    alwaysVerified?: boolean;
    role?: (broken: boolean) => string;
    rows?: (n: number) => number;
    summary?: (n: number) => string;
    empty?: string;
    emptyChain?: string;
    wholeChain?: (n: number) => string;
    brokenChain?: (line: number) => string;
    brokenPanel?: (line: number) => string;
  }
  /**
   * An app whose audit page is there once the Audit button was pressed, and shows what the log held when the page was
   * opened or Refresh was last pressed.
   */
  function app(over: Over = {}): App {
    let open = false;
    let shown: Verdict | null = null;
    return {
      evaluate(expression) {
        if (isClick(expression, '=== "Audit log"')) {
          open = true;
          shown = verdict();
        }
        if (isClick(expression, '=== "Refresh"') && open) shown = verdict();
        const broken = shown !== null && shown.brokenAt !== null && !over.alwaysVerified;
        const n = shown?.lines ?? 0;
        if (expression.includes('[aria-label="Chain check"]') && expression.includes("textContent")) {
          if (!open) return "";
          if (shown === null) return over.emptyChain ?? "";
          return broken ? (over.brokenChain ?? ((line) => `Chain broken at line ${line}: the record before it is missing`))(shown.brokenAt!) : (over.wholeChain ?? ((count) => `Chain verified: all ${count} records are in order`))(n);
        }
        if (expression.includes('getAttribute("role")')) return open ? (over.role ?? ((b) => (b ? "alert" : "status")))(broken) : "";
        if (expression.includes(".al-table tbody tr")) return open ? (over.rows ?? ((count) => count))(n) : 0;
        if (expression.includes('[aria-label="Summary"]')) return open ? (over.summary ?? ((count) => `${count} records, newest first.`))(n) : "";
        if (panelText(expression, ".audit-panel")) {
          if (!open) return "";
          if (shown === null) return over.empty ?? "No audit records yet";
          return broken ? (over.brokenPanel ?? ((line) => `Chain broken at line ${line}`))(shown.brokenAt!) : `Chain verified: all ${n} records are in order`;
        }
        return undefined;
      }
    };
  }
  const calls = [{ command: "audit_log_read", ok: true } as RawCall];

  it("passes all ten of its checks against an app that checks the chain properly, and records three pictures in order", async () => {
    const seen = await play(audit, app(), calls);
    expect(seen.checks).toHaveLength(10);
    expect(failed(seen)).toEqual([]);
    expect(seen.captures.map((c) => [c.label, c.scope])).toEqual([["no-log", ".audit-panel"], ["whole", ".audit-panel"], ["broken", ".audit-panel"]]);
    expect(seen.captures.every((c) => JSON.stringify(c.kinds) === JSON.stringify(everyKind))).toBe(true);
    expect(seen.dataDirs).toEqual(["end"]);
    expect(seen.memory).toEqual(["end"]);
  });

  it("leaves the log it wrote in the app's folder: twelve records minus the fifth, so the break is at line 5", async () => {
    await play(audit, app(), calls);
    expect(verdict()).toEqual({ lines: 11, brokenAt: 5 });
  });

  it("fails the no-log check when the page does not say there are no records, whatever else it says", async () => {
    const name = "with no log the page says there are no records";
    expect(failed(await play(audit, app({ empty: "Nothing to show" }), calls))).toEqual([name]);
    // the words must be the page's own: "No audit" alone is not "No audit records yet"
    expect(failed(await play(audit, app({ empty: "No audit log found" }), calls))).toEqual([name]);
  });

  it("fails the not-verified check when the page says the chain is verified although there is no log", async () => {
    expect(failed(await play(audit, app({ emptyChain: "Chain verified: all 0 records are in order" }), calls))).toEqual(["with no log the page does not say the chain is verified"]);
  });

  it("fails the whole-log check unless the page says the chain is verified and all 12 records are in order", async () => {
    const name = "a whole log of 12 records is verified, and says all 12 are in order";
    expect(failed(await play(audit, app({ wholeChain: (n) => `Chain verified: all ${n - 1} records are in order` }), calls))).toEqual([name]);
    expect(failed(await play(audit, app({ wholeChain: () => "verified" }), calls))).toEqual([name]);
    expect(failed(await play(audit, app({ wholeChain: () => "" }), calls))).toEqual([name]);
  });

  it("fails the broken-chain checks when an app cannot see a record that was deleted from the middle", async () => {
    const seen = failed(await play(audit, app({ alwaysVerified: true }), calls));
    expect(seen).toContain("a record deleted from the middle breaks the chain at the line after it");
    expect(seen).toContain("the break is an alert");
  });

  it("fails the broken-chain check when the page names another line, or only says it is broken", async () => {
    const name = "a record deleted from the middle breaks the chain at the line after it";
    expect(failed(await play(audit, app({ brokenChain: (line) => `Chain broken at line ${line + 1}` }), calls))).toEqual([name]);
    expect(failed(await play(audit, app({ brokenChain: () => "the chain is broken" }), calls))).toEqual([name]);
  });

  it("fails the last check when the page still says 'Chain verified' once the chain is broken", async () => {
    expect(failed(await play(audit, app({ brokenPanel: (line) => `Chain broken at line ${line}. Chain verified before it.` }), calls))).toEqual(["the page does not say 'Chain verified' anywhere once it is broken"]);
  });

  it("fails the verdict-role checks when the verdict is the wrong kind of message", async () => {
    expect(failed(await play(audit, app({ role: (b) => (b ? "status" : "alert") }), calls))).toEqual(["the verdict is a status and not an alert", "the break is an alert"]);
  });

  it("fails the row and summary checks when the page lists the wrong number of records", async () => {
    expect(failed(await play(audit, app({ rows: (n) => n - 1 }), calls))).toEqual(["all 12 records are listed"]);
    expect(failed(await play(audit, app({ summary: (n) => `${n} records.` }), calls))).toEqual(["the summary says 12 records, newest first"]);
  });

  it("fails the verdict checks when the verdict has no role at all", async () => {
    expect(failed(await play(audit, app({ role: () => "" }), calls))).toEqual(["the verdict is a status and not an alert", "the break is an alert"]);
  });

  it("does not count audit_log_read as answered when it has no ok yet", async () => {
    expect(failed(await play(audit, app(), [{ command: "audit_log_read" }]))).toEqual(["the page read the log with audit_log_read and was answered"]);
  });

  it("fails the call check when the page did not read the log through audit_log_read", async () => {
    expect(failed(await play(audit, app(), [{ command: "audit_log_read", ok: false } as RawCall]))).toEqual(["the page read the log with audit_log_read and was answered"]);
    expect(failed(await play(audit, app(), []))).toEqual(["the page read the log with audit_log_read and was answered"]);
  });

  // The steps a person takes. Without one of them the page shows nothing new, so the scenario cannot pass.
  it("does not pass when the Audit page is never opened", async () => {
    const inner = app();
    const skip: App = { evaluate: (e, s) => (isClick(e, '=== "Audit log"') ? undefined : inner.evaluate(e, s)) };
    expect(failed(await play(audit, skip, calls)).length).toBeGreaterThan(0);
  });

  it("does not pass when Refresh is never pressed: the page keeps showing the log it first read", async () => {
    const inner = app();
    const skip: App = { evaluate: (e, s) => (isClick(e, '=== "Refresh"') ? undefined : inner.evaluate(e, s)) };
    expect(failed(await play(audit, skip, calls))).toContain("a whole log of 12 records is verified, and says all 12 are in order");
  });

  it("needs a fresh page before it asks the page anything", async () => {
    const scenario: Scenario = { ...audit, run: (ctx) => audit.run({ ...ctx, freshPage: async () => undefined }) };
    await expect(play(scenario, app(), calls)).rejects.toThrow("the page was never made fresh");
  });
});
