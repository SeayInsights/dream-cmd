// The runner's own parts, tested without the app: reading its arguments, the guard that stops it deleting a real
// profile, masking, the outline of the accessibility tree, the comparison of repeated runs, and that every scenario the
// inventory can name exists. The last describe drives the real app once; it runs only when BEHAVIOR_EXE names a build
// made for the harness (see behavior/README.md), and is skipped, not passed, otherwise.
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createServer, type Server } from "node:http";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import type { ProcessInfo } from "../src/tools/memoryMeasure.ts";
import { BEHAVIOR_IDENTIFIER, cleanData, dataDirsFor, exeCarriesIdentifier, guardExe, guardIdentifier, leftoverCheck, ownTree, processesStartedWith, stillAlive, watchedProcesses, webViewArguments } from "./lib/app.ts";
import { createRecorder, stableDigest, type EvidenceEntry, type Run } from "./lib/evidence.ts";
import { INSTRUMENT_SCRIPT, VOLATILE_MASKS, compactAxTree, listDir, normalizeCalls, pathMasks } from "./lib/page.ts";
import { loadInventory, summarize } from "./inventory.ts";
import { parseArgs, runBuild } from "./run.ts";
import { scenarioIds, scenarios } from "./scenarios/index.ts";
import { compareRuns } from "./lib/stability.ts";

let scratch = "";
beforeEach(() => {
  scratch = mkdtempSync(join(tmpdir(), "behavior-run-test-"));
});
afterEach(() => {
  rmSync(scratch, { recursive: true, force: true });
});

describe("reading the arguments", () => {
  it("needs the build to run and a folder for the evidence", () => {
    expect(() => parseArgs([])).toThrow("--exe is required");
    expect(() => parseArgs(["--exe", "a.exe"])).toThrow("--out is required");
  });

  it("defaults to the harness identifier, port 9222 and every scenario", () => {
    const o = parseArgs(["--exe", "a.exe", "--out", "out"]);
    expect(o).toMatchObject({ identifier: BEHAVIOR_IDENTIFIER, port: 9222, scenarios: [...scenarioIds], sha: null, keepWork: false });
  });

  it("takes a list of scenarios, and refuses one the runner does not have", () => {
    expect(parseArgs(["--exe", "a", "--out", "o", "--scenarios", "audit,files"]).scenarios).toEqual(["audit", "files"]);
    expect(() => parseArgs(["--exe", "a", "--out", "o", "--scenarios", "audit,nope"])).toThrow('no scenario "nope"');
  });

  it("refuses a flag it does not know, a flag with no value and a port that is not a number", () => {
    expect(() => parseArgs(["--exe", "a", "--out", "o", "--wat", "1"])).toThrow("unknown option --wat");
    expect(() => parseArgs(["--exe", "a", "--out"])).toThrow("--out needs a value");
    expect(() => parseArgs(["--exe", "a", "--out", "o", "--port", "x"])).toThrow("--port must be a number");
  });

  it("accepts --keep-work as a switch and --sha as the commit the build was made from", () => {
    const o = parseArgs(["--exe", "a", "--out", "o", "--keep-work", "--sha", "abc123"]);
    expect(o.keepWork).toBe(true);
    expect(o.sha).toBe("abc123");
  });
});

describe("how the webview is started", () => {
  it("opens the debugging port asked for and draws text in grayscale only, so two runs of one build draw it the same", () => {
    expect(webViewArguments(9333)).toBe("--remote-debugging-port=9333 --disable-lcd-text");
  });
});

describe("which processes are the app's", () => {
  const proc = (pid: number, ppid: number, name = "x.exe"): ProcessInfo => ({ pid, ppid, name, commandLine: "", privateWorkingSet: 1, workingSet: 1, privateBytes: 1 });
  // measured 2026-12-15: OneDrive.Sync.Service.exe (started a day earlier) named a parent pid that Windows later gave to
  // the app, so the process table showed it as the app's child and the run reported a process left behind
  const all = [proc(100, 1, "dream-command.exe"), proc(7, 100, "OneDrive.Sync.Service.exe"), proc(8, 100, "msedgewebview2.exe"), proc(9, 8, "msedgewebview2.exe"), proc(5, 1, "other.exe")];
  const created = new Map<number, number>([[100, 1000], [7, 10], [8, 1100], [9, 1200], [5, 900]]);

  it("leaves out a process that started before the app, even if the table names the app as its parent", () => {
    const owned = processesStartedWith(all, created, 100);
    expect(owned.map((p) => p.pid).sort((a, b) => a - b)).toEqual([8, 9, 100]);
  });

  // measured 2026-12-15 (behavior replay): the app was given a pid an earlier parent had held, and ten of that parent's
  // orphans, still running, were counted as the app's children: 17 processes and 400 MiB where a clean run has 7 and 172
  it("does not count the orphans of an earlier process that held the app's pid, nor anything they started", () => {
    const orphans = [proc(70, 100, "orphan.exe"), proc(71, 70, "orphan-child.exe")];
    const table = [...all, ...orphans];
    const made = new Map(created).set(70, 20).set(71, 30);
    expect(processesStartedWith(table, made, 100).map((p) => p.pid).sort((a, b) => a - b)).toEqual([8, 9, 100]);
    expect(ownTree(table, made, 100).members.map((p) => p.pid).sort((a, b) => a - b)).toEqual([8, 9, 100]);
  });

  it("gives the tree and the strays apart, so a count of the tree is not a count of the strays", () => {
    const stray: ProcessInfo = { ...proc(60, 1, "msedgewebview2.exe"), commandLine: "msedgewebview2.exe --user-data-dir=C:\\data\\x" };
    const member: ProcessInfo = { ...proc(61, 100, "msedgewebview2.exe"), commandLine: "msedgewebview2.exe --user-data-dir=C:\\data\\x" };
    const made = new Map(created).set(60, 1500).set(61, 1500);
    const own = ownTree([...all, stray, member], made, 100);
    expect(own.members.map((p) => p.pid)).toContain(61);
    expect(own.strays.map((p) => p.pid)).toEqual([60]);
    // the leftover check is made from the same list, so a stray must be in it too
    expect(processesStartedWith([...all, stray, member], made, 100).map((p) => p.pid)).toEqual(expect.arrayContaining([60, 61]));
  });

  it("keeps a process that started in the same millisecond as the app, and keeps everything when the app's own start is unknown", () => {
    const same = new Map(created).set(8, 1000);
    expect(processesStartedWith(all, same, 100).map((p) => p.pid)).toContain(8);
    const noRoot = new Map(created);
    noRoot.delete(100);
    expect(processesStartedWith(all, noRoot, 100).map((p) => p.pid).sort((a, b) => a - b)).toEqual([7, 8, 9, 100]);
  });

  it("keeps a process whose start time was never read as alive when it is still there, whatever start time it shows now", () => {
    expect(stillAlive([{ pid: 50, created: null }], new Map([[50, 999]]), new Set([50]))).toEqual([50]);
  });

  it("does not count a process as gone because its start time cannot be read now", () => {
    expect(stillAlive([{ pid: 8, created: 1100 }], new Map(), new Set([8]))).toEqual([8]);
  });

  it("keeps a process whose start time is unknown, so a child that appeared between two readings is not dropped", () => {
    const owned = processesStartedWith([...all, proc(11, 8)], created, 100);
    expect(owned.map((p) => p.pid)).toContain(11);
  });

  it("says a process is still alive only if the same process is there: a pid given to a newer process is not", () => {
    const known = [{ pid: 8, created: 1100 }, { pid: 9, created: 1200 }, { pid: 50, created: null }];
    const now = new Map<number, number>([[8, 1100], [9, 7777]]);
    expect(stillAlive(known, now, new Set([8, 9, 50]))).toEqual([8, 50]);
  });

  it("says nothing is alive when none of the pids is there", () => {
    expect(stillAlive([{ pid: 8, created: 1100 }], new Map(), new Set())).toEqual([]);
  });
});

describe("watchedProcesses", () => {
  const proc = (pid: number, ppid: number): ProcessInfo => ({ pid, ppid, name: "x.exe", commandLine: "", privateWorkingSet: 1, workingSet: 1, privateBytes: 1 });

  it("watches the app's tree with each process's start time, and says the table was read", () => {
    const r = watchedProcesses(100, { processes: () => [proc(100, 1), proc(8, 100)], creationTimes: () => new Map([[100, 1000], [8, 1100]]) });
    expect(r.treeRead).toBe(true);
    expect(r.known).toEqual([{ pid: 100, created: 1000 }, { pid: 8, created: 1100 }]);
  });

  it("falls back to the app's own pid, and says the table was not read, when either read fails", () => {
    const fail = () => {
      throw new Error("powershell failed");
    };
    for (const read of [
      { processes: fail, creationTimes: () => new Map<number, number>() },
      { processes: () => [proc(100, 1)], creationTimes: fail }
    ]) {
      expect(watchedProcesses(100, read)).toEqual({ known: [{ pid: 100, created: null }], treeRead: false });
    }
  });
});

describe("leftoverCheck", () => {
  it("passes when the process table was read and nothing is left", () => {
    expect(leftoverCheck({ leftover: [], treeRead: true })).toEqual({ ok: true, detail: "" });
  });

  it("fails and names the pids that are left", () => {
    const r = leftoverCheck({ leftover: [12, 34], treeRead: true });
    expect(r.ok).toBe(false);
    expect(r.detail).toBe("12,34");
  });

  // a read that failed leaves only the app's own pid to watch: "nothing left" then means "nothing of what could be seen"
  it("fails, and says why, when the process table could not be read, even though nothing is left of what was watched", () => {
    const r = leftoverCheck({ leftover: [], treeRead: false });
    expect(r.ok).toBe(false);
    expect(r.detail).toMatch(/could not read the process table.*only the app itself/);
  });
});

describe("the guard that keeps a run away from a real profile", () => {
  it("accepts the harness identifier and no other", () => {
    expect(() => guardIdentifier(BEHAVIOR_IDENTIFIER)).not.toThrow();
    for (const bad of ["com.twinrootsllc.dreamcommand", "", "behavior", "../x.behavior", "com.x.behavior/extra", "com.x.behaviour"]) {
      expect(() => guardIdentifier(bad), bad).toThrow("does not end in .behavior");
    }
  });

  it("holds the pattern at both ends: nothing may come before the first segment, and the first segment may not be empty", () => {
    // a pattern with no start anchor would accept a path that merely ends the right way; one that lets the first segment be
    // empty would accept a name that starts with a dot
    for (const bad of ["../com.x.behavior", "a/b.c.behavior", "..\\com.x.behavior", "x y.z.behavior", " com.x.behavior", "Com.x.behavior", ".x.behavior", ".com.x.behavior", "com..behavior", "com.x.behavior\n"]) {
      expect(() => guardIdentifier(bad), JSON.stringify(bad)).toThrow("does not end in .behavior");
    }
    for (const good of ["com.x.behavior", "a1.b-2.c3.behavior"]) expect(() => guardIdentifier(good), good).not.toThrow();
  });

  it("names the two folders an identifier owns", () => {
    const dirs = dataDirsFor(BEHAVIOR_IDENTIFIER, { APPDATA: "C:\\R", LOCALAPPDATA: "C:\\L" });
    expect(dirs).toEqual({ appData: join("C:\\R", BEHAVIOR_IDENTIFIER), local: join("C:\\L", BEHAVIOR_IDENTIFIER) });
    expect(() => dataDirsFor(BEHAVIOR_IDENTIFIER, {})).toThrow("APPDATA and LOCALAPPDATA are not set");
  });

  it("deletes those two folders and nothing beside them", () => {
    const roaming = join(scratch, "R");
    const local = join(scratch, "L");
    for (const [root, id] of [[roaming, BEHAVIOR_IDENTIFIER], [roaming, "com.twinrootsllc.dreamcommand"], [local, BEHAVIOR_IDENTIFIER], [local, "com.twinrootsllc.dreamcommand"]] as const) {
      mkdirSync(join(root, id), { recursive: true });
      writeFileSync(join(root, id, "file.txt"), "x");
    }
    const removed = cleanData(BEHAVIOR_IDENTIFIER, { APPDATA: roaming, LOCALAPPDATA: local });
    expect(removed).toHaveLength(2);
    expect(existsSync(join(roaming, BEHAVIOR_IDENTIFIER))).toBe(false);
    expect(existsSync(join(local, BEHAVIOR_IDENTIFIER))).toBe(false);
    expect(existsSync(join(roaming, "com.twinrootsllc.dreamcommand", "file.txt"))).toBe(true);
    expect(existsSync(join(local, "com.twinrootsllc.dreamcommand", "file.txt"))).toBe(true);
  });

  it("deletes nothing when the identifier is a real one", () => {
    const roaming = join(scratch, "R");
    mkdirSync(join(roaming, "com.twinrootsllc.dreamcommand"), { recursive: true });
    writeFileSync(join(roaming, "com.twinrootsllc.dreamcommand", "keep.txt"), "x");
    expect(() => cleanData("com.twinrootsllc.dreamcommand", { APPDATA: roaming, LOCALAPPDATA: roaming })).toThrow("does not end in .behavior");
    expect(existsSync(join(roaming, "com.twinrootsllc.dreamcommand", "keep.txt"))).toBe(true);
  });
});

describe("the guard that checks the build itself, not just the name it is run under", () => {
  // What a real normal build carries (read from a debug build of this repo, 2026-12-15): the prefix, the way the app names
  // its bundle, and no ".behavior" after it. A build made for the harness carries the whole identifier.
  const normal = Buffer.concat([Buffer.from("MZ junk"), Buffer.from("com.twinrootsllc.dreamcommandmainindex.htmldefault-src"), Buffer.from("more junk")]);
  const made = Buffer.concat([Buffer.from("MZ junk"), Buffer.from(`${BEHAVIOR_IDENTIFIER}index.htmldefault-src`), Buffer.from("more junk")]);

  it("finds the harness identifier in a build made for the harness, and not in a normal build that only shares its prefix", () => {
    writeFileSync(join(scratch, "made.exe"), made);
    writeFileSync(join(scratch, "normal.exe"), normal);
    expect(exeCarriesIdentifier(join(scratch, "made.exe"), BEHAVIOR_IDENTIFIER)).toBe(true);
    expect(exeCarriesIdentifier(join(scratch, "normal.exe"), BEHAVIOR_IDENTIFIER)).toBe(false);
  });

  it("finds the identifier at the very start and the very end of the file", () => {
    writeFileSync(join(scratch, "start.exe"), Buffer.from(BEHAVIOR_IDENTIFIER));
    writeFileSync(join(scratch, "end.exe"), Buffer.concat([Buffer.alloc(100_000, 1), Buffer.from(BEHAVIOR_IDENTIFIER)]));
    expect(exeCarriesIdentifier(join(scratch, "start.exe"), BEHAVIOR_IDENTIFIER)).toBe(true);
    expect(exeCarriesIdentifier(join(scratch, "end.exe"), BEHAVIOR_IDENTIFIER)).toBe(true);
  });

  it("says no for a file that is empty or one byte short of the identifier", () => {
    writeFileSync(join(scratch, "empty.exe"), Buffer.alloc(0));
    writeFileSync(join(scratch, "short.exe"), Buffer.from(BEHAVIOR_IDENTIFIER.slice(0, -1)));
    expect(exeCarriesIdentifier(join(scratch, "empty.exe"), BEHAVIOR_IDENTIFIER)).toBe(false);
    expect(exeCarriesIdentifier(join(scratch, "short.exe"), BEHAVIOR_IDENTIFIER)).toBe(false);
  });

  it("refuses a build that does not carry the identifier, and says which identifier it looked for and how to make a build", () => {
    writeFileSync(join(scratch, "normal.exe"), normal);
    expect(() => guardExe(join(scratch, "normal.exe"), BEHAVIOR_IDENTIFIER)).toThrow(/does not carry the identifier com\.twinrootsllc\.dreamcommand\.behavior.*behavior:build/s);
  });

  it("judges the build by its bytes and not by its name: a normal build in a file named for the identifier is refused", () => {
    mkdirSync(join(scratch, BEHAVIOR_IDENTIFIER), { recursive: true });
    const named = join(scratch, BEHAVIOR_IDENTIFIER, `${BEHAVIOR_IDENTIFIER}.exe`);
    writeFileSync(named, normal);
    expect(named).toContain(BEHAVIOR_IDENTIFIER);
    expect(exeCarriesIdentifier(named, BEHAVIOR_IDENTIFIER)).toBe(false);
    expect(() => guardExe(named, BEHAVIOR_IDENTIFIER)).toThrow(/does not carry the identifier/);
  });

  it("accepts a build that carries it, and says when there is no such file", () => {
    writeFileSync(join(scratch, "made.exe"), made);
    expect(() => guardExe(join(scratch, "made.exe"), BEHAVIOR_IDENTIFIER)).not.toThrow();
    expect(() => guardExe(join(scratch, "absent.exe"), BEHAVIOR_IDENTIFIER)).toThrow(/no such executable/);
  });

  /** Something that answers on a port the way the app's debugging port does, so a run that probes it is told it is busy. */
  async function answeringPort(): Promise<{ port: number; server: Server }> {
    const server = createServer((_req, res) => res.end("{}"));
    await new Promise<void>((resolve) => server.listen(0, "127.0.0.1", resolve));
    return { port: (server.address() as { port: number }).port, server };
  }

  it("refuses a normal build before it asks about the port: on a busy port the answer is still about the build", async () => {
    const { port, server } = await answeringPort();
    try {
      writeFileSync(join(scratch, "normal.exe"), normal);
      const refused = runBuild({ exe: join(scratch, "normal.exe"), out: join(scratch, "out"), identifier: BEHAVIOR_IDENTIFIER, port, scenarios: ["files"], sha: null, keepWork: false, runs: 1 });
      await expect(refused).rejects.toThrow(/does not carry the identifier/);
      await expect(refused).rejects.not.toThrow(/already answers on port/);
    } finally {
      server.close();
    }
  });

  it("checks the build for the identifier the run was given, not for the harness's own", async () => {
    const { port, server } = await answeringPort();
    try {
      // a build made for the harness, run under another identifier that also ends in .behavior: it does not carry that one
      writeFileSync(join(scratch, "made.exe"), made);
      const refused = runBuild({ exe: join(scratch, "made.exe"), out: join(scratch, "out"), identifier: "com.example.other.behavior", port, scenarios: ["files"], sha: null, keepWork: false, runs: 1 });
      await expect(refused).rejects.toThrow(/does not carry the identifier com\.example\.other\.behavior/);
    } finally {
      server.close();
    }
  });

  it("goes on to the port once the build is right: on a busy port a harness build is told so", async () => {
    const { port, server } = await answeringPort();
    try {
      writeFileSync(join(scratch, "made.exe"), made);
      await expect(runBuild({ exe: join(scratch, "made.exe"), out: join(scratch, "out"), identifier: BEHAVIOR_IDENTIFIER, port, scenarios: ["files"], sha: null, keepWork: false, runs: 1 })).rejects.toThrow(/already answers on port/);
    } finally {
      server.close();
    }
  });

  it("stops a run on a normal build before it deletes anything, opens a window or touches the port", async () => {
    const roaming = join(scratch, "R");
    const local = join(scratch, "L");
    for (const root of [roaming, local]) {
      mkdirSync(join(root, BEHAVIOR_IDENTIFIER), { recursive: true });
      writeFileSync(join(root, BEHAVIOR_IDENTIFIER, "keep.txt"), "x");
    }
    writeFileSync(join(scratch, "normal.exe"), normal);
    const saved = { APPDATA: process.env.APPDATA, LOCALAPPDATA: process.env.LOCALAPPDATA };
    process.env.APPDATA = roaming;
    process.env.LOCALAPPDATA = local;
    try {
      // port 1 would be refused or busy if it were ever asked; the build is refused first
      await expect(runBuild({ exe: join(scratch, "normal.exe"), out: join(scratch, "out"), identifier: BEHAVIOR_IDENTIFIER, port: 1, scenarios: ["files"], sha: null, keepWork: false, runs: 1 })).rejects.toThrow(/does not carry the identifier/);
    } finally {
      process.env.APPDATA = saved.APPDATA;
      process.env.LOCALAPPDATA = saved.LOCALAPPDATA;
    }
    expect(existsSync(join(roaming, BEHAVIOR_IDENTIFIER, "keep.txt"))).toBe(true);
    expect(existsSync(join(local, BEHAVIOR_IDENTIFIER, "keep.txt"))).toBe(true);
    expect(existsSync(join(scratch, "out"))).toBe(false);
  });
});

describe("masking a folder that differs every run", () => {
  const masks = pathMasks("C:\\Temp\\run-123", "<work>");
  const apply = (text: string) => masks.reduce((t, [pattern, replacement]) => t.split(pattern as string).join(replacement), text);

  it("masks it as plain text, with forward slashes, as the app's verbatim form and as JSON-escaped text", () => {
    expect(apply("C:\\Temp\\run-123\\src")).toBe("<work>\\src");
    expect(apply("C:/Temp/run-123/src")).toBe("<work>/src");
    expect(apply("\\\\?\\C:\\Temp\\run-123\\src")).toBe("<work>\\src");
    expect(apply('"C:\\\\Temp\\\\run-123\\\\src"')).toBe('"<work>\\\\src"');
    expect(apply('"\\\\\\\\?\\\\C:\\\\Temp\\\\run-123"')).toBe('"<work>"');
  });

  it("leaves another folder alone", () => {
    expect(apply("C:\\Temp\\run-124\\src")).toBe("C:\\Temp\\run-124\\src");
  });
});

describe("masking what the app makes up each run", () => {
  const masked = (text: string) => {
    const rec = createRecorder(scratch, VOLATILE_MASKS);
    return readFileSync(join(scratch, rec.record("m", "t", "text", text).file), "utf8");
  };

  it("masks a channel id and a callback id, as seen in recorded runs", () => {
    expect(masked('"onChange": "__CHANNEL__:3990417892",')).toBe('"onChange": "__CHANNEL__:<id>",');
    expect(masked("[TAURI] Couldn't find callback id 234095244. This might happen")).toBe("[TAURI] Couldn't find callback id <id>. This might happen");
  });

  it("masks the modified time in a file version and keeps its size and content hash", () => {
    expect(masked("72-1797360351783767500-f315fab8bc194c99")).toBe("72-<mtime>-f315fab8bc194c99");
    expect(masked("72-1797360360871271100-f315fab8bc194c99")).toBe("72-<mtime>-f315fab8bc194c99");
    expect(masked("106-1797360352706500300-23ee85504382751a")).toBe("106-<mtime>-23ee85504382751a");
  });

  it("does not hide a change of content: two versions with different hashes stay different", () => {
    expect(masked("72-1797360351783767500-f315fab8bc194c99")).not.toBe(masked("72-1797360351783767500-0000000000000000"));
  });

  it("leaves ordinary numbers and dates alone", () => {
    expect(masked("12 records, 2026-11-19T12:00:00Z, line 5, 3260 bytes")).toBe("12 records, 2026-11-19T12:00:00Z, line 5, 3260 bytes");
  });
});

describe("the accessibility outline", () => {
  const nodes = [
    { nodeId: "1", role: { value: "RootWebArea" }, name: { value: "Dream Command" }, childIds: ["2"] },
    { nodeId: "2", role: { value: "generic" }, childIds: ["3", "6"] },
    { nodeId: "3", role: { value: "banner" }, childIds: ["4"] },
    { nodeId: "4", role: { value: "button" }, name: { value: "Files" }, childIds: ["5"], parentId: "3" },
    { nodeId: "5", role: { value: "StaticText" }, name: { value: "Files" }, parentId: "4" },
    { nodeId: "6", role: { value: "textbox" }, name: { value: "Folder" }, value: { value: "C:\\x" }, parentId: "2" },
    { nodeId: "7", ignored: true, role: { value: "button" }, name: { value: "hidden" }, parentId: "2" }
  ];
  it("lists what a screen reader meets, indented by containment, without text nodes, wrappers or ignored nodes", () => {
    expect(compactAxTree(nodes)).toEqual(["banner", '  button "Files"', 'textbox "Folder" = "C:\\x"']);
  });

  it("can be limited to the subtree of one element, so a panel is recorded without the window around it", () => {
    const scoped = nodes.map((n) => (n.nodeId === "3" ? { ...n, backendDOMNodeId: 42 } : n));
    expect(compactAxTree(scoped, 42)).toEqual(["banner", '  button "Files"']);
  });

  it("refuses a scope that has no node in the tree, since an empty outline would read as a panel with nothing in it", () => {
    expect(() => compactAxTree(nodes, 999)).toThrow("has no node in the accessibility tree");
  });
});

describe("the calls the page made", () => {
  it("leaves out the event plugin and sorts the rest so the order two commands finish in is not a difference", () => {
    const out = normalizeCalls([
      { command: "plugin:event|listen", args: { event: "x", handler: 7123 } },
      { command: "git_status", args: { path: "b" }, ok: true },
      { command: "fs_list", args: { path: "b" }, ok: true },
      { command: "fs_list", args: { path: "a" }, ok: true }
    ]);
    expect(out.map((c) => [c.command, (c.args as { path: string }).path])).toEqual([
      ["fs_list", "a"],
      ["fs_list", "b"],
      ["git_status", "b"]
    ]);
  });
});

describe("the script that logs the page's Tauri commands", () => {
  /** Runs the real script against a fake page whose fetch is `fake`, and returns the page's own view of it. */
  function pageWith(fake: (url: string, init?: { body?: unknown }) => Promise<Response>) {
    const win: Record<string, unknown> = { fetch: fake };
    const doc = { readyState: "complete", getElementById: () => null, createElement: () => ({ id: "", textContent: "" }), head: { appendChild: () => {} }, documentElement: { appendChild: () => {} }, addEventListener: () => {} };
    new Function("window", "document", INSTRUMENT_SCRIPT)(win, doc);
    return win as { fetch: (url: string, init?: unknown) => Promise<Response>; __behavior: { calls: Array<Record<string, unknown>>; pending: number; bridge: boolean } };
  }

  it("logs a command with its decoded name, its arguments and its answer, and passes the answer on untouched", async () => {
    const page = pageWith(async () => new Response('{"files":["a.txt"]}', { status: 200 }));
    const response = await page.fetch("http://ipc.localhost/fs_list", { body: '{"path":"C:\\\\x"}' });
    expect(await response.json()).toEqual({ files: ["a.txt"] });
    expect(page.__behavior.bridge).toBe(true);
    expect(page.__behavior.pending).toBe(0);
    expect(page.__behavior.calls).toEqual([{ command: "fs_list", args: { path: "C:\\x" }, ok: true, result: { files: ["a.txt"] } }]);
  });

  it("decodes a plugin command's name, and logs a command that failed with its error text and ok false", async () => {
    const page = pageWith(async () => new Response("that folder does not exist", { status: 500 }));
    await page.fetch("http://ipc.localhost/plugin%3Aevent%7Clisten", { body: "{}" });
    await page.fetch("http://ipc.localhost/fs_list", { body: '{"path":"nope"}' });
    expect(page.__behavior.calls.map((c) => [c.command, c.ok, c.result])).toEqual([
      ["plugin:event|listen", false, "that folder does not exist"],
      ["fs_list", false, "that folder does not exist"]
    ]);
  });

  it("logs a call whose request itself failed, and lets the failure through", async () => {
    const page = pageWith(async () => {
      throw new Error("the network is down");
    });
    await expect(page.fetch("http://ipc.localhost/git_status", { body: "{}" })).rejects.toThrow("the network is down");
    expect(page.__behavior.calls).toEqual([{ command: "git_status", args: {}, ok: false, error: "the network is down" }]);
    expect(page.__behavior.pending).toBe(0);
  });

  it("does not log a fetch that is not a Tauri command", async () => {
    const page = pageWith(async () => new Response("<html></html>"));
    await page.fetch("http://localhost:5173/index.html");
    await page.fetch("https://example.com/ipc.localhost/fs_list");
    // the Tauri address inside another site's address must not count either (this is what holds the ^ in the pattern)
    await page.fetch("https://example.com/?u=http://ipc.localhost/fs_list");
    expect(page.__behavior.calls).toEqual([]);
  });

  it("records a binary body as a size, not as text", async () => {
    const page = pageWith(async () => new Response("{}"));
    await page.fetch("http://ipc.localhost/pty_write", { body: new Uint8Array([1, 2, 3]) });
    expect(page.__behavior.calls[0]!.args).toEqual({ binaryBytes: 3 });
  });
});

describe("listing a folder", () => {
  it("lists files with size and hash, sorted, with forward slashes, and says when the folder is not there", () => {
    mkdirSync(join(scratch, "d", "sub"), { recursive: true });
    writeFileSync(join(scratch, "d", "b.txt"), "bb");
    writeFileSync(join(scratch, "d", "sub", "a.txt"), "a");
    const listing = listDir(join(scratch, "d"));
    expect(listing.exists).toBe(true);
    expect(listing.files.map((f) => [f.path, f.bytes])).toEqual([["b.txt", 2], ["sub/a.txt", 1]]);
    expect(listing.files[0]!.sha256).toMatch(/^[0-9a-f]{64}$/);
    expect(listDir(join(scratch, "nope"))).toEqual({ exists: false, files: [] });
  });

  it("hashes only the files it is told to, and still lists the others by size", () => {
    mkdirSync(join(scratch, "d", "audit"), { recursive: true });
    mkdirSync(join(scratch, "d", "sessions"), { recursive: true });
    writeFileSync(join(scratch, "d", "audit", "audit.jsonl"), "log");
    writeFileSync(join(scratch, "d", "sessions", "sessions.db"), "database");
    const listing = listDir(join(scratch, "d"), (path) => path.startsWith("audit/"));
    expect(listing.files.map((f) => [f.path, f.bytes, f.sha256 === null])).toEqual([
      ["audit/audit.jsonl", 3, false],
      ["sessions/sessions.db", 8, true]
    ]);
  });
});

describe("the scenarios", () => {
  it("has an implementation, with its own id and a summary, for every id the inventory may name", () => {
    expect(Object.keys(scenarios).sort()).toEqual([...scenarioIds].sort());
    for (const id of scenarioIds) {
      expect(scenarios[id].id).toBe(id);
      expect(scenarios[id].summary.length).toBeGreaterThan(20);
    }
  });

  it("says in plain numbers how much of the inventory the scenarios drive", () => {
    const inventory = loadInventory(join(import.meta.dirname, "inventory.json"));
    const summary = summarize(inventory, scenarioIds);
    expect(summary.withScenario).toBeGreaterThan(0);
    expect(summary.withScenario + summary.withoutScenario.length).toBe(summary.features);
  });
});

// ---- comparing repeated runs ---------------------------------------------------------------------------------
function entry(scenario: string, name: string, sha: string, kind: EvidenceEntry["kind"] = "text"): EvidenceEntry {
  return { scenario, name, kind, file: `${scenario}/${name}.txt`, bytes: 1, sha256: sha };
}
function run(entries: EvidenceEntry[], checks: Run["checks"] = []): Run {
  return {
    schema: 1,
    build: { sha: "abc", identifier: BEHAVIOR_IDENTIFIER },
    scenarios: ["files"],
    volatile: { startedAt: "t", finishedAt: "t", outDir: "o", exe: "e" },
    entries,
    checks
  };
}

describe("comparing runs of the same build", () => {
  const same = () => run([entry("files", "tree-text", "aa"), entry("files", "tree-shot", "bb", "screenshot")], [{ scenario: "files", name: "opens", ok: true, detail: "" }]);

  it("finds nothing unstable when every run saw the same, and counts what it compared", () => {
    const result = compareRuns([same(), same(), same()]);
    expect(result).toMatchObject({ runs: 3, items: 3, unstable: [], digestsAgree: true, failing: [] });
  });

  it("names a piece of evidence that came out differently, and how many versions there were", () => {
    const odd = run([entry("files", "tree-text", "ZZ"), entry("files", "tree-shot", "bb", "screenshot")], [{ scenario: "files", name: "opens", ok: true, detail: "" }]);
    const result = compareRuns([same(), odd, same()]);
    expect(result.unstable).toEqual([{ scenario: "files", name: "tree-text", kind: "evidence", detail: "2 different versions in 3 runs" }]);
    expect(result.digestsAgree).toBe(false);
  });

  it("does not count memory as a difference: it is measured, not reproduced", () => {
    const withMemory = (sha: string) => run([entry("files", "end-memory", sha, "memory")]);
    const result = compareRuns([withMemory("m1"), withMemory("m2")]);
    expect(result.unstable).toEqual([]);
    expect(result.items).toBe(0);
    expect(result.digestsAgree).toBe(true);
    expect(stableDigest(withMemory("m1"))).toBe(stableDigest(withMemory("m2")));
  });

  it("names a check that passed in some runs and failed in others", () => {
    const failing = run([entry("files", "tree-text", "aa"), entry("files", "tree-shot", "bb", "screenshot")], [{ scenario: "files", name: "opens", ok: false, detail: "no" }]);
    const result = compareRuns([same(), failing, same()]);
    expect(result.unstable).toEqual([{ scenario: "files", name: "opens", kind: "check", detail: "passed in 2 of 3 runs" }]);
    expect(result.failing).toEqual([]);
  });

  it("lists a check that failed in every run as failing, not as unstable", () => {
    const failing = () => run([entry("files", "tree-text", "aa")], [{ scenario: "files", name: "opens", ok: false, detail: "no" }]);
    const result = compareRuns([failing(), failing()]);
    expect(result.unstable).toEqual([]);
    expect(result.failing).toEqual(["files: opens"]);
  });

  it("names evidence that some runs did not record at all", () => {
    const short = run([entry("files", "tree-text", "aa")], [{ scenario: "files", name: "opens", ok: true, detail: "" }]);
    const result = compareRuns([same(), short, same()]);
    expect(result.unstable).toEqual([{ scenario: "files", name: "tree-shot", kind: "presence", detail: "recorded in 2 of 3 runs" }]);
  });

  it("refuses to compare no runs", () => {
    expect(() => compareRuns([])).toThrow("no runs to compare");
  });
});

// ---- one real run, only when asked for -----------------------------------------------------------------------
describe.skipIf(!process.env.BEHAVIOR_EXE)("one real run of the app (BEHAVIOR_EXE)", () => {
  it("passes every check, leaves no process behind, and records every kind of evidence the inventory promises", async () => {
    const out = join(scratch, "real");
    const result = await runBuild({
      exe: process.env.BEHAVIOR_EXE!,
      out,
      identifier: BEHAVIOR_IDENTIFIER,
      port: Number(process.env.BEHAVIOR_PORT ?? 9222),
      scenarios: [...scenarioIds],
      sha: null,
      keepWork: false,
      runs: 1
    });
    expect(result.failed).toEqual([]);
    expect(result.leftover).toEqual([]);
    expect(existsSync(join(out, "run.json"))).toBe(true);

    const onDisk = JSON.parse(readFileSync(join(out, "run.json"), "utf8")) as Run;
    const inventory = loadInventory(join(import.meta.dirname, "inventory.json"));
    for (const feature of inventory.features) {
      if (feature.scenario === null) continue;
      const kinds = new Set(onDisk.entries.filter((e) => e.scenario === feature.scenario).map((e) => e.kind));
      for (const wanted of feature.evidence) expect(kinds.has(wanted), `${feature.id} promises ${wanted}`).toBe(true);
    }
  }, 600_000);
});
