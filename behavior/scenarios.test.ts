// The three scenario bodies, run against a scripted stand-in for the page. The stand-in answers only what each scenario
// reads, from the files the scenario itself writes (the audit log is judged with the real hash function), so a scenario
// that wrote the wrong fixture would fail here. Each check is then shown to be able to fail: an app that behaves
// differently makes that one check, and only that one, go red. The real app runs them in the BEHAVIOR_EXE test.
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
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

/** What the app answers to an expression, or undefined to fall through to the next rule. */
type Answer = (expression: string, seen: Seen) => unknown;

async function play(scenario: Scenario, answer: Answer, calls: RawCall[]): Promise<Seen> {
  const seen: Seen = { checks: [], captures: [], dataDirs: [], memory: [], clicks: [], inserted: [], fresh: 0 };
  const cdp: Cdp = {
    async send(method, params) {
      if (method === "Input.insertText") seen.inserted.push(String((params as { text: string }).text));
      return undefined as never;
    },
    async evaluate(expression) {
      if (expression.includes("el.click()")) seen.clicks.push(expression);
      const found = answer(expression, seen);
      // anything the scenario waits for (`until`) is there at once; only what it reads has to be answered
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

// ---- files -------------------------------------------------------------------------------------------------------
describe("the files scenario", () => {
  const EDIT = "// edited by the behavior harness\n";
  const project = () => join(scratch, "work", "files-project", "src", "App.tsx");
  /** An app that lists the project, shows the file as it is on disk, and writes what is typed to disk. */
  function app(over: { bar?: string; tree?: string[]; shown?: (disk: string) => string; save?: boolean; panel?: string } = {}): Answer {
    let saved = false;
    return (expression, seen) => {
      if (expression.includes(".top-bar button") && expression.includes(".map(")) return over.bar ?? "Files,Sessions,Tasks,Audit,Connectors";
      if (expression.includes('getAttribute("data-name"))') && expression.includes(".map(")) return over.tree ?? ["README.md", "package.json", "src"];
      if (expression.trim() === 'document.querySelector(".cm-content").innerText') {
        const disk = readFileSync(project(), "utf8");
        return (over.shown ?? ((d) => d))(disk);
      }
      if (panelText(expression, ".workspace-panel")) return over.panel ?? "Files\nsrc";
      if (expression.includes("el.click()") && expression.includes('"Save"') && seen.inserted.length > 0 && over.save !== false && !saved) {
        // pressing Save writes what was typed in front of the file
        writeFileSync(project(), seen.inserted.join("") + readFileSync(project(), "utf8"));
        saved = true;
      }
      return undefined;
    };
  }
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
    expect(failed(await play(files, app({ bar: "Files,Sessions,Tasks,Audit" }), calls))).toEqual(["the top bar offers Files, Sessions, Tasks, Audit and Connectors"]);
  });

  it("fails the tree check when an entry is missing or one too many is listed", async () => {
    expect(failed(await play(files, app({ tree: ["README.md", "src"] }), calls))).toEqual(["the tree lists README.md, package.json and src"]);
    expect(failed(await play(files, app({ tree: ["README.md", "package.json", "src", "extra"] }), calls))).toEqual(["the tree lists README.md, package.json and src"]);
  });

  it("fails the editor check when the editor shows something other than the file on disk", async () => {
    expect(failed(await play(files, app({ shown: () => "something else" }), calls))).toEqual(["the editor shows the file as it is on disk"]);
  });

  it("fails the disk check when the app says it saved and wrote nothing", async () => {
    expect(failed(await play(files, app({ save: false }), calls))).toEqual(["the file on disk now has the edit and everything it had before"]);
  });

  it("fails the disk check when the app wrote the edit over the file instead of in front of it", async () => {
    const overwrite: Answer = (expression, seen) => {
      if (expression.includes("el.click()") && expression.includes('"Save"')) writeFileSync(project(), seen.inserted.join(""));
      return app({ save: false })(expression, seen);
    };
    expect(failed(await play(files, overwrite, calls))).toEqual(["the file on disk now has the edit and everything it had before"]);
  });

  it("fails each call check when the page did not make that call, or was not answered", async () => {
    expect(failed(await play(files, app(), [call("fs_read", "src/App.tsx"), call("fs_write", "src/App.tsx")]))).toEqual(["the page asked for the folder with fs_list and was answered"]);
    expect(failed(await play(files, app(), [call("fs_list"), call("fs_write", "src/App.tsx")]))).toEqual(["the page read the file with fs_read and was answered"]);
    expect(failed(await play(files, app(), [call("fs_list"), call("fs_read", "src/App.tsx")]))).toEqual(["the page wrote it with fs_write and was answered"]);
    expect(failed(await play(files, app(), [call("fs_list"), call("fs_read", "src/other.ts"), call("fs_write", "src/App.tsx")]))).toEqual(["the page read the file with fs_read and was answered"]);
    expect(failed(await play(files, app(), [call("fs_list"), call("fs_read", "src/App.tsx"), { command: "fs_write", ok: false, args: { path: "src/App.tsx" } }]))).toEqual(["the page wrote it with fs_write and was answered"]);
  });

  it("fails the last check when the panel still says there are unsaved changes", async () => {
    expect(failed(await play(files, app({ panel: "Unsaved changes" }), calls))).toEqual(["the panel no longer says there are unsaved changes"]);
  });
});

// ---- changes -----------------------------------------------------------------------------------------------------
describe("the changes scenario", () => {
  const root = () => join(scratch, "work", "changes-project");
  /** An app whose git panel shows a clean repository until a file is added from outside, then the list, then a diff. */
  function app(over: { clean?: string; listed?: string; diff?: string } = {}): Answer {
    return (expression, seen) => {
      if (panelText(expression, ".git-panel")) {
        if (!existsSync(join(root(), "notes.txt"))) return over.clean ?? "main\nNo changes";
        const diffOpen = seen.clicks.some((c) => c.includes("button.git-file"));
        return diffOpen ? (over.diff ?? "main\nREADME.md\nnotes.txt\n+Edited from outside the app.") : (over.listed ?? "main\nREADME.md\nnotes.txt");
      }
      return undefined;
    };
  }
  const calls = [call("git_status"), call("git_watch"), call("git_diff")];

  it("passes all seven of its checks against an app that behaves as it expects, and records four pictures in order", async () => {
    const seen = await play(changes, app(), calls);
    expect(seen.checks).toHaveLength(7);
    expect(failed(seen)).toEqual([]);
    expect(seen.captures.map((c) => [c.label, c.scope])).toEqual([["clean", ".workspace-panel"], ["dirty", ".workspace-panel"], ["diff", ".workspace-panel"]]);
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

  it("fails the branch check when the branch is not main", async () => {
    expect(failed(await play(changes, app({ clean: "No changes\ndev" }), calls))).toEqual(["the branch is main"]);
  });

  it("fails each call check when the page did not make the call", async () => {
    expect(failed(await play(changes, app(), [call("git_watch"), call("git_diff")]))).toEqual(["the page asked for the status with git_status and was answered"]);
    expect(failed(await play(changes, app(), [call("git_status"), call("git_diff")]))).toEqual(["the page started a watcher with git_watch"]);
    expect(failed(await play(changes, app(), [call("git_status"), call("git_watch")]))).toEqual(["the page asked for the diff with git_diff and was answered"]);
  });
});

// ---- audit -------------------------------------------------------------------------------------------------------
describe("the audit scenario", () => {
  const logPath = () => join(scratch, "appdata", "audit", "audit.jsonl");
  /** Reads the log the scenario wrote and says what an app that checks the chain would say about it. */
  function verdict(): { lines: number; brokenAt: number | null } | null {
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
  function app(over: { alwaysVerified?: boolean; role?: (broken: boolean) => string; rows?: (n: number) => number; summary?: (n: number) => string; empty?: string } = {}): Answer {
    return (expression) => {
      const v = verdict();
      const broken = v !== null && v.brokenAt !== null && !over.alwaysVerified;
      if (expression.includes('[aria-label="Chain check"]') && expression.includes("textContent")) {
        return v === null ? "" : broken ? `Chain broken at line ${v.brokenAt}: the record before it is missing` : `Chain verified: all ${v.lines} records are in order`;
      }
      if (expression.includes('getAttribute("role")')) return (over.role ?? ((b) => (b ? "alert" : "status")))(broken);
      if (expression.includes(".al-table tbody tr")) return (over.rows ?? ((n) => n))(v?.lines ?? 0);
      if (expression.includes('[aria-label="Summary"]')) return (over.summary ?? ((n) => `${n} records, newest first.`))(v?.lines ?? 0);
      if (panelText(expression, ".audit-panel")) return v === null ? (over.empty ?? "No audit records yet") : broken ? `Chain broken at line ${v.brokenAt}` : `Chain verified: all ${v.lines} records are in order`;
      return undefined;
    };
  }
  const calls = [{ command: "audit_log_read", ok: true } as RawCall];

  it("passes all ten of its checks against an app that checks the chain properly, and records three pictures in order", async () => {
    const seen = await play(audit, app(), calls);
    expect(seen.checks).toHaveLength(10);
    expect(failed(seen)).toEqual([]);
    expect(seen.captures.map((c) => [c.label, c.scope])).toEqual([["no-log", ".audit-panel"], ["whole", ".audit-panel"], ["broken", ".audit-panel"]]);
    expect(seen.dataDirs).toEqual(["end"]);
    expect(seen.memory).toEqual(["end"]);
  });

  it("leaves the log it wrote in the app's folder: twelve records minus the fifth, so the break is at line 5", async () => {
    await play(audit, app(), calls);
    expect(verdict()).toEqual({ lines: 11, brokenAt: 5 });
  });

  it("fails the no-log check when the page does not say there are no records", async () => {
    expect(failed(await play(audit, app({ empty: "Nothing to show" }), calls))).toEqual(["with no log the page says there are no records"]);
  });

  it("fails the broken-chain checks when an app cannot see a record that was deleted from the middle", async () => {
    const seen = failed(await play(audit, app({ alwaysVerified: true }), calls));
    expect(seen).toContain("a record deleted from the middle breaks the chain at the line after it");
    expect(seen).toContain("the break is an alert");
  });

  it("fails the verdict-role checks when the verdict is the wrong kind of message", async () => {
    expect(failed(await play(audit, app({ role: (b) => (b ? "status" : "alert") }), calls))).toEqual(["the verdict is a status and not an alert", "the break is an alert"]);
  });

  it("fails the row and summary checks when the page lists the wrong number of records", async () => {
    expect(failed(await play(audit, app({ rows: (n) => n - 1 }), calls))).toEqual(["all 12 records are listed"]);
    expect(failed(await play(audit, app({ summary: (n) => `${n} records.` }), calls))).toEqual(["the summary says 12 records, newest first"]);
  });

  it("fails the call check when the page did not read the log through audit_log_read", async () => {
    expect(failed(await play(audit, app(), [{ command: "audit_log_read", ok: false } as RawCall]))).toEqual(["the page read the log with audit_log_read and was answered"]);
    expect(failed(await play(audit, app(), []))).toEqual(["the page read the log with audit_log_read and was answered"]);
  });
});
