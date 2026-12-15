// Tests of the harness library: the CDP client, waiting, the evidence recorder and the fixtures. Everything here runs
// without the app; the real WebSocket and the real window are exercised by the runner (behavior/run.test.ts and the
// recorded runs in docs/measurements).
import { createHash } from "node:crypto";
import { execFileSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { createCdp, pickPage, type Transport } from "./cdp.ts";
import { createRecorder, stableDigest, stableJson } from "./evidence.ts";
import {
  AUDIT_GENESIS,
  applyOutsideEdit,
  auditEntryHash,
  auditLines,
  createProjectBasic,
  writeAuditLog
} from "./fixture.ts";
import { until } from "./wait.ts";

let scratch = "";
beforeEach(() => {
  scratch = mkdtempSync(join(tmpdir(), "behavior-lib-"));
});
afterEach(() => {
  rmSync(scratch, { recursive: true, force: true });
});

// ---- a transport that talks to the test instead of a window --------------------------------------------------
function fakeTransport() {
  const sent: Array<{ id: number; method: string; params: unknown }> = [];
  let onMessage: (data: string) => void = () => {};
  let onClose: () => void = () => {};
  let closed = false;
  const transport: Transport = {
    send: (data) => {
      sent.push(JSON.parse(data));
    },
    onMessage: (handler) => {
      onMessage = handler;
    },
    onClose: (handler) => {
      onClose = handler;
    },
    close: () => {
      closed = true;
      onClose();
    }
  };
  return {
    transport,
    sent,
    reply: (message: unknown) => onMessage(JSON.stringify(message)),
    raw: (text: string) => onMessage(text),
    drop: () => onClose(),
    wasClosed: () => closed
  };
}

describe("the CDP client", () => {
  it("numbers its calls and gives each answer to the call it belongs to, whatever order the answers come in", async () => {
    const t = fakeTransport();
    const cdp = createCdp(t.transport);
    const first = cdp.send("Page.enable");
    const second = cdp.send("Runtime.enable", { a: 1 });
    expect(t.sent.map((m) => [m.id, m.method])).toEqual([
      [1, "Page.enable"],
      [2, "Runtime.enable"]
    ]);
    expect(t.sent[1]!.params).toEqual({ a: 1 });
    t.reply({ id: 2, result: { which: "second" } });
    t.reply({ id: 1, result: { which: "first" } });
    await expect(first).resolves.toEqual({ which: "first" });
    await expect(second).resolves.toEqual({ which: "second" });
  });

  it("rejects a call the browser answers with an error, naming the method and the browser's words", async () => {
    const t = fakeTransport();
    const cdp = createCdp(t.transport);
    const call = cdp.send("DOM.nope");
    t.reply({ id: 1, error: { code: -32601, message: "'DOM.nope' wasn't found" } });
    await expect(call).rejects.toThrow("DOM.nope: 'DOM.nope' wasn't found");
  });

  it("evaluates a page expression by value, waiting for a promise", async () => {
    const t = fakeTransport();
    const cdp = createCdp(t.transport);
    const value = cdp.evaluate<number>("1 + 1");
    expect(t.sent[0]).toMatchObject({ method: "Runtime.evaluate", params: { expression: "1 + 1", awaitPromise: true, returnByValue: true } });
    t.reply({ id: 1, result: { result: { type: "number", value: 2 } } });
    await expect(value).resolves.toBe(2);
  });

  it("throws what the page threw, and does not return a value when the page script failed", async () => {
    const t = fakeTransport();
    const cdp = createCdp(t.transport);
    const value = cdp.evaluate("boom()");
    t.reply({ id: 1, result: { exceptionDetails: { text: "Uncaught", exception: { description: "ReferenceError: boom is not defined" } } } });
    await expect(value).rejects.toThrow("ReferenceError: boom is not defined");
  });

  it("hands browser events to the handlers of that method only, and stops when a handler is removed", () => {
    const t = fakeTransport();
    const cdp = createCdp(t.transport);
    const logged: unknown[] = [];
    const other: unknown[] = [];
    const off = cdp.on("Runtime.consoleAPICalled", (params) => logged.push(params));
    cdp.on("Runtime.exceptionThrown", (params) => other.push(params));
    t.reply({ method: "Runtime.consoleAPICalled", params: { type: "log" } });
    expect(logged).toEqual([{ type: "log" }]);
    expect(other).toEqual([]);
    off();
    t.reply({ method: "Runtime.consoleAPICalled", params: { type: "error" } });
    expect(logged).toHaveLength(1);
  });

  it("rejects a call that is never answered, naming the method, instead of waiting forever", async () => {
    const t = fakeTransport();
    const cdp = createCdp(t.transport);
    await expect(cdp.send("Page.captureScreenshot", {}, { timeoutMs: 20 })).rejects.toThrow("Page.captureScreenshot: no answer within 20 ms");
  });

  it("rejects every waiting call when the connection drops, and every later call at once", async () => {
    const t = fakeTransport();
    const cdp = createCdp(t.transport);
    const waiting = cdp.send("Page.enable");
    t.drop();
    await expect(waiting).rejects.toThrow("the connection closed");
    await expect(cdp.send("Runtime.enable")).rejects.toThrow("the connection closed");
  });

  it("counts a message that is not JSON and keeps working", async () => {
    const t = fakeTransport();
    const cdp = createCdp(t.transport);
    t.raw("this is not json");
    expect(cdp.malformedMessages()).toBe(1);
    const call = cdp.send("Page.enable");
    t.reply({ id: 1, result: {} });
    await expect(call).resolves.toEqual({});
  });

  it("closes the transport when asked", () => {
    const t = fakeTransport();
    createCdp(t.transport).close();
    expect(t.wasClosed()).toBe(true);
  });
});

describe("choosing the page to drive", () => {
  const pages = [
    { type: "page", url: "devtools://devtools/bundled/inspector.html", webSocketDebuggerUrl: "ws://x/1" },
    { type: "service_worker", url: "http://tauri.localhost/sw.js", webSocketDebuggerUrl: "ws://x/2" },
    { type: "page", url: "http://tauri.localhost/", webSocketDebuggerUrl: "ws://x/3" },
    { type: "page", url: "http://localhost:5199/", webSocketDebuggerUrl: "ws://x/4" }
  ];
  it("takes the first real page: not a DevTools page, not a worker", () => {
    expect(pickPage(pages)?.webSocketDebuggerUrl).toBe("ws://x/3");
  });
  it("takes the page whose address contains the text asked for", () => {
    expect(pickPage(pages, { urlIncludes: "localhost:5199" })?.webSocketDebuggerUrl).toBe("ws://x/4");
  });
  it("says there is no page rather than taking some other one", () => {
    expect(pickPage(pages, { urlIncludes: "nowhere" })).toBeUndefined();
    expect(pickPage([])).toBeUndefined();
  });
});

describe("waiting", () => {
  it("returns the first truthy answer, trying again while the answer is falsy or the check throws", async () => {
    let calls = 0;
    const value = await until("a third call", () => {
      calls += 1;
      if (calls === 1) return false;
      if (calls === 2) throw new Error("not yet");
      return "there";
    }, { intervalMs: 1 });
    expect(value).toBe("there");
    expect(calls).toBe(3);
  });

  it("times out saying what it waited for and the last error the check gave", async () => {
    await expect(until("the window", () => { throw new Error("no page yet"); }, { timeoutMs: 30, intervalMs: 5 })).rejects.toThrow(
      "timed out after 30 ms waiting for: the window (last error: no page yet)"
    );
  });

  it("times out with no last error when the check only ever said no", async () => {
    await expect(until("a tab", () => false, { timeoutMs: 20, intervalMs: 5 })).rejects.toThrow("timed out after 20 ms waiting for: a tab");
  });
});

describe("the evidence recorder", () => {
  const sha = (bytes: Buffer | string) => createHash("sha256").update(bytes).digest("hex");

  it("writes each piece of evidence under its scenario and records its hash and size, as the file really is", () => {
    const rec = createRecorder(scratch);
    const entry = rec.record("files", "tree", "text", "src\nREADME.md\n");
    expect(entry).toMatchObject({ scenario: "files", name: "tree", kind: "text", file: "files/tree.txt", bytes: 14 });
    const onDisk = readFileSync(join(scratch, "files", "tree.txt"));
    expect(entry.sha256).toBe(sha(onDisk));
    expect(onDisk.length).toBe(entry.bytes);
  });

  it("keeps a screenshot as the bytes it was given, and masks nothing in it", () => {
    const rec = createRecorder(scratch, [["PNG", "XXX"]]);
    const png = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
    const entry = rec.record("files", "shot", "screenshot", png);
    expect(entry.file).toBe("files/shot.png");
    expect(readFileSync(join(scratch, entry.file)).equals(png)).toBe(true);
  });

  it("writes structured evidence as JSON with sorted keys, so two runs that agree write the same bytes", () => {
    const a = createRecorder(join(scratch, "a")).record("files", "calls", "calls", { b: 1, a: { d: 2, c: 3 } });
    const b = createRecorder(join(scratch, "b")).record("files", "calls", "calls", { a: { c: 3, d: 2 }, b: 1 });
    expect(a.sha256).toBe(b.sha256);
    expect(stableJson({ b: 1, a: [2, { z: 1, y: 2 }] })).toBe('{\n  "a": [\n    2,\n    {\n      "y": 2,\n      "z": 1\n    }\n  ],\n  "b": 1\n}\n');
  });

  it("masks what differs between runs (a temp folder, a time) in text before it is hashed and written", () => {
    const rec = createRecorder(scratch, [
      [scratch, "<out>"],
      [/\d{2}:\d{2}:\d{2}/, "<time>"]
    ]);
    const entry = rec.record("audit", "summary", "text", `log at ${scratch}\\audit.jsonl read 12:34:56 and again 01:02:03`);
    expect(readFileSync(join(scratch, entry.file), "utf8")).toBe("log at <out>\\audit.jsonl read <time> and again <time>");
  });

  it("refuses a second piece of evidence of the same name in a scenario, and a name that could leave the folder", () => {
    const rec = createRecorder(scratch);
    rec.record("files", "tree", "text", "one");
    expect(() => rec.record("files", "tree", "text", "two")).toThrow('"files/tree" was already recorded');
    rec.record("changes", "tree", "text", "same name, other scenario");
    for (const bad of ["../escape", "a/b", "a\\b", "", ".hidden", "x".repeat(81)]) {
      expect(() => rec.record("files", bad, "text", "x")).toThrow("is not a safe evidence name");
    }
    expect(() => rec.record("../files", "ok", "text", "x")).toThrow("is not a safe scenario id");
    expect(() => rec.record("files", "ok2", "vibes" as never, "x")).toThrow('"vibes" is not a kind of evidence');
  });

  it("records checks with their verdict, and lists the failed ones", () => {
    const rec = createRecorder(scratch);
    rec.check("files", "opens the folder", true);
    rec.check("files", "saves the file", false, "the file on disk was unchanged");
    expect(rec.checks()).toHaveLength(2);
    expect(rec.failed()).toEqual([{ scenario: "files", name: "saves the file", ok: false, detail: "the file on disk was unchanged" }]);
  });

  it("writes run.json, and its stable digest ignores when and where the run happened but not what it saw", () => {
    const meta = (startedAt: string, outDir: string) => ({
      build: { sha: "abc123", identifier: "com.example.behavior" },
      scenarios: ["files"],
      volatile: { startedAt, finishedAt: startedAt, outDir, exe: "C:\\one\\dream-command.exe" }
    });
    const a = createRecorder(join(scratch, "a"));
    a.record("files", "tree", "text", "same");
    a.check("files", "opens", true);
    const runA = a.finish(meta("2026-12-15T10:00:00Z", "A"));
    const b = createRecorder(join(scratch, "b"));
    b.record("files", "tree", "text", "same");
    b.check("files", "opens", true);
    const runB = b.finish(meta("2026-12-15T11:00:00Z", "B"));
    expect(existsSync(join(scratch, "a", "run.json"))).toBe(true);
    expect(JSON.parse(readFileSync(join(scratch, "a", "run.json"), "utf8")).entries).toEqual(runA.entries);
    expect(stableDigest(runA)).toBe(stableDigest(runB));

    const c = createRecorder(join(scratch, "c"));
    c.record("files", "tree", "text", "different");
    c.check("files", "opens", true);
    expect(stableDigest(c.finish(meta("2026-12-15T10:00:00Z", "C")))).not.toBe(stableDigest(runA));
    const d = createRecorder(join(scratch, "d"));
    d.record("files", "tree", "text", "same");
    d.check("files", "opens", false, "now failing");
    expect(stableDigest(d.finish(meta("2026-12-15T10:00:00Z", "D")))).not.toBe(stableDigest(runA));
  });
});

describe("the fixture project", () => {
  const git = (cwd: string, ...args: string[]) => execFileSync("git", args, { cwd, encoding: "utf8" }).replace(/\r\n/g, "\n");

  it("is a git repository with two commits and a clean tree, and the same head every time it is made", () => {
    const one = createProjectBasic(join(scratch, "one"));
    const two = createProjectBasic(join(scratch, "two"));
    expect(one.head).toBe(two.head);
    expect(one.head).toMatch(/^[0-9a-f]{40}$/);
    expect(git(one.root, "rev-list", "--count", "HEAD").trim()).toBe("2");
    expect(git(one.root, "status", "--porcelain").trim()).toBe("");
    expect(one.files).toEqual(["README.md", "package.json", "src/App.tsx", "src/util.ts"]);
    for (const file of one.files) expect(existsSync(join(one.root, file))).toBe(true);
  });

  it("writes files with unix line endings whatever git is configured to do on this machine", () => {
    const { root } = createProjectBasic(join(scratch, "eol"));
    expect(readFileSync(join(root, "README.md"), "utf8")).not.toContain("\r");
    expect(readFileSync(join(root, "src", "App.tsx"), "utf8")).not.toContain("\r");
  });

  it("refuses to build over a folder that already exists, so it can never touch a real project", () => {
    const first = createProjectBasic(join(scratch, "again"));
    expect(() => createProjectBasic(join(scratch, "again"))).toThrow("already exists");
    expect(existsSync(first.root)).toBe(true);
  });

  it("makes an edit from outside the app: one modified file and one new file, and says which", () => {
    const { root } = createProjectBasic(join(scratch, "edit"));
    const changes = applyOutsideEdit(root);
    expect(changes).toEqual({ modified: ["README.md"], untracked: ["notes.txt"] });
    expect(git(root, "status", "--porcelain").split("\n").filter(Boolean).sort()).toEqual([" M README.md", "?? notes.txt"]);
  });
});

describe("the audit log fixture", () => {
  const first = { at: "2026-11-19T12:00:00Z", who: "owner", what: "policy.change", scope: "project:demo", decision: "deny", detail: null };

  it("hashes as the Rust code does, against the vectors src-tauri/tests/audit_log.rs pins from an independent script", () => {
    const a = auditEntryHash(0, first, AUDIT_GENESIS);
    expect(a).toBe("fdd7f830790baafc8918029e528db1b73c08d272bce984c1a18919dc278d4619");
    const second = { at: "2026-11-19T12:05:00Z", who: "agent:main", what: "approval.decision", scope: "session", decision: "allow", detail: 'run cargo test é ü — "quoted"' };
    expect(auditEntryHash(1, second, a)).toBe("28db15d0b802b09883da2569a44816bbf221e46c430af8b413692119f81755a4");
    expect(auditEntryHash(0, { ...first, decision: "", detail: "" }, AUDIT_GENESIS)).toBe("ff7c28f7d4c1bfd8e18040273e350d067ad646cb4e57d12fdfffa3585664b04a");
  });

  it("makes a chain whose every record points at the one before it and carries its own hash", () => {
    const lines = auditLines(6).map((line) => JSON.parse(line));
    expect(lines).toHaveLength(6);
    expect(lines[0].prev).toBe(AUDIT_GENESIS);
    for (let i = 1; i < lines.length; i++) expect(lines[i].prev).toBe(lines[i - 1].hash);
    for (const record of lines) expect(record.hash).toBe(auditEntryHash(record.seq, record, record.prev));
  });

  it("writes the log where the app reads it, under the app data folder, replacing a log that was there", () => {
    const dir = join(scratch, "appdata");
    writeAuditLog(dir, auditLines(3));
    writeAuditLog(dir, auditLines(2));
    const text = readFileSync(join(dir, "audit", "audit.jsonl"), "utf8");
    expect(text.split("\n").filter(Boolean)).toHaveLength(2);
    expect(text.endsWith("\n")).toBe(true);
  });
});
