// The stability command, tested with the runner replaced by a stand-in that returns recorded runs: how many times it runs
// and where it writes each, what stability.json says, the spread of memory, and the four things that make it exit 1.
import { describe, expect, it } from "vitest";
import type { CheckResult, EvidenceEntry, Run } from "./lib/evidence.ts";
import { BEHAVIOR_IDENTIFIER } from "./lib/app.ts";
import type { RunOptions, RunResult } from "./run.ts";
import { runStability, type StabilityDeps } from "./stability.ts";

const MIB = 1024 * 1024;

function entry(scenario: string, name: string, sha: string, kind: EvidenceEntry["kind"] = "text"): EvidenceEntry {
  return { scenario, name, kind, file: `${scenario}/${name}.${kind === "memory" ? "json" : "txt"}`, bytes: 1, sha256: sha };
}
function run(entries: EvidenceEntry[], checks: CheckResult[] = [], scenarios = ["files"]): Run {
  return { schema: 1, build: { sha: "abc", identifier: BEHAVIOR_IDENTIFIER }, scenarios, volatile: { startedAt: "t", finishedAt: "t", outDir: "o", exe: "e" }, entries, checks };
}
const ok = (name: string, passed = true): CheckResult => ({ scenario: "files", name, ok: passed, detail: "" });

const options = (runs: number): RunOptions => ({ exe: "a.exe", out: "OUT", identifier: BEHAVIOR_IDENTIFIER, port: 9222, scenarios: ["files"], sha: "abc", keepWork: false, runs });

function harness(results: Array<Partial<RunResult> & { run: Run }>, memory: Record<string, number> = {}) {
  const started: RunOptions[] = [];
  const written = new Map<string, string>();
  const made: string[] = [];
  const log: string[] = [];
  let i = 0;
  const deps: StabilityDeps = {
    async runBuild(o) {
      started.push(o);
      const r = results[Math.min(i++, results.length - 1)]!;
      return { run: r.run, failed: r.failed ?? [], leftover: r.leftover ?? [] };
    },
    mkdir: (path) => void made.push(path),
    readText(path) {
      const normal = path.replace(/\\/g, "/");
      const found = Object.entries(memory).find(([key]) => normal.endsWith(`/${key}`));
      if (found === undefined) throw new Error(`no such file ${path}`);
      return JSON.stringify({ privateWorkingSet: found[1] });
    },
    writeText: (path, text) => void written.set(path.replace(/\\/g, "/"), text),
    log: (line) => void log.push(line)
  };
  return { deps, started, written, made, log };
}
const stable = () => run([entry("files", "tree", "aa")], [ok("opens")]);

describe("runStability", () => {
  it("runs the build the number of times asked, each into its own numbered folder, one run at a time", async () => {
    const h = harness([{ run: stable() }]);
    await runStability(options(3), h.deps);
    expect(h.started.map((o) => o.out.replace(/\\/g, "/").split("/").pop())).toEqual(["run-01", "run-02", "run-03"]);
    expect(h.started.every((o) => o.runs === 1 && o.exe === "a.exe" && o.port === 9222)).toBe(true);
    expect(h.made.some((p) => p.replace(/\\/g, "/").endsWith("/OUT"))).toBe(true);
  });

  it("numbers folders with two digits, so ten runs sort in order", async () => {
    const h = harness([{ run: stable() }]);
    await runStability(options(10), h.deps);
    expect(h.started[9]!.out.replace(/\\/g, "/").endsWith("run-10")).toBe(true);
    expect(h.started[0]!.out.replace(/\\/g, "/").endsWith("run-01")).toBe(true);
  });

  it("exits 0 and writes stability.json when every run saw the same and nothing was left behind", async () => {
    const h = harness([{ run: stable() }]);
    const outcome = await runStability(options(3), h.deps);
    expect(outcome.exitCode).toBe(0);
    const file = [...h.written.entries()].find(([path]) => path.endsWith("/stability.json"));
    expect(file).toBeDefined();
    const report = JSON.parse(file![1]) as Record<string, unknown>;
    expect(report).toMatchObject({ runs: 3, items: 2, unstable: [], failing: [], digestsAgree: true, flakeRate: 0, processesLeftBehind: 0, scenarios: ["files"] });
    expect(report.build).toEqual({ sha: "abc", identifier: BEHAVIOR_IDENTIFIER });
    expect(file![1].endsWith("\n")).toBe(true);
  });

  it("says how many pieces of evidence and checks each run made, and one line for the totals", async () => {
    const h = harness([{ run: stable(), failed: [ok("x", false)], leftover: [] }]);
    await runStability(options(2), h.deps);
    expect(h.log[0]).toBe("run 1/2: 1 pieces of evidence, 1 checks failed, 0 processes left");
    expect(h.log).toContain("2 runs, 2 items compared, 0 unstable, 0 failing, digests agree");
  });

  it("exits 1 when a piece of evidence came out differently, and names it", async () => {
    const h = harness([{ run: stable() }, { run: run([entry("files", "tree", "ZZ")], [ok("opens")]) }]);
    const outcome = await runStability(options(2), h.deps);
    expect(outcome.exitCode).toBe(1);
    expect(h.log.some((l) => l.includes("unstable: files/tree (evidence): 2 different versions in 2 runs"))).toBe(true);
    const report = JSON.parse([...h.written.entries()].find(([p]) => p.endsWith("/stability.json"))![1]) as { flakeRate: number };
    expect(report.flakeRate).toBeCloseTo(1 / 2);
  });

  it("exits 1 when a check failed in every run, and names it as failing", async () => {
    const h = harness([{ run: run([entry("files", "tree", "aa")], [ok("opens", false)]) }]);
    const outcome = await runStability(options(2), h.deps);
    expect(outcome.exitCode).toBe(1);
    expect(h.log.some((l) => l.includes("failing in every run: files: opens"))).toBe(true);
  });

  it("exits 1 when the runs differ only in what they ran, so no single item is unstable but the digests differ", async () => {
    const h = harness([{ run: stable() }, { run: run([entry("files", "tree", "aa")], [ok("opens")], ["files", "audit"]) }]);
    const outcome = await runStability(options(2), h.deps);
    expect(outcome.exitCode).toBe(1);
    expect(h.log.some((l) => l.includes("digests DIFFER"))).toBe(true);
  });

  it("exits 1 when a process was left behind in any run, and adds the runs' leftovers up", async () => {
    const h = harness([{ run: stable(), leftover: [11] }, { run: stable(), leftover: [] }, { run: stable(), leftover: [12, 13] }]);
    const outcome = await runStability(options(3), h.deps);
    expect(outcome.exitCode).toBe(1);
    const report = JSON.parse([...h.written.entries()].find(([p]) => p.endsWith("/stability.json"))![1]) as { processesLeftBehind: number };
    expect(report.processesLeftBehind).toBe(3);
  });

  it("reports flakeRate 0, not NaN, when there was nothing to compare", async () => {
    const h = harness([{ run: run([], []) }]);
    await runStability(options(2), h.deps);
    const report = JSON.parse([...h.written.entries()].find(([p]) => p.endsWith("/stability.json"))![1]) as { flakeRate: number };
    expect(report.flakeRate).toBe(0);
  });

  it("summarises memory at each point it was measured: smallest, median and largest in MiB to one decimal, sorted by point", async () => {
    const mem = (sha = "m") => run([entry("files", "end-memory", sha, "memory"), entry("audit", "end-memory", sha, "memory")], [ok("opens")]);
    const files = (n: number) => `run-0${n}/files/end-memory.json`;
    const audit = (n: number) => `run-0${n}/audit/end-memory.json`;
    const h = harness([{ run: mem() }], {
      [files(1)]: 170 * MIB, [files(2)]: 190.04 * MIB, [files(3)]: 180 * MIB,
      [audit(1)]: 100 * MIB, [audit(2)]: 110 * MIB, [audit(3)]: 130 * MIB
    });
    await runStability(options(3), h.deps);
    const report = JSON.parse([...h.written.entries()].find(([p]) => p.endsWith("/stability.json"))![1]) as { memory: Array<{ at: string; runs: number; minMiB: number; medianMiB: number; maxMiB: number }> };
    expect(report.memory).toEqual([
      { at: "audit/end-memory", runs: 3, minMiB: 100, medianMiB: 110, maxMiB: 130 },
      { at: "files/end-memory", runs: 3, minMiB: 170, medianMiB: 180, maxMiB: 190 }
    ]);
  });

  it("takes the median of two middle values when the number of runs is even, and only counts runs that measured the point", async () => {
    const withMemory = run([entry("files", "end-memory", "m", "memory")], [ok("opens")]);
    const without = run([], [ok("opens")]);
    const h = harness([{ run: withMemory }, { run: without }, { run: withMemory }, { run: withMemory }], {
      "run-01/files/end-memory.json": 100 * MIB,
      "run-03/files/end-memory.json": 200 * MIB,
      "run-04/files/end-memory.json": 300 * MIB
    });
    await runStability(options(4), h.deps);
    const report = JSON.parse([...h.written.entries()].find(([p]) => p.endsWith("/stability.json"))![1]) as { memory: Array<{ runs: number; medianMiB: number }> };
    expect(report.memory).toEqual([expect.objectContaining({ runs: 3, medianMiB: 200 })]);
  });

  it("takes the mean of the two middle values for four measurements", async () => {
    const r = () => run([entry("files", "end-memory", "m", "memory")], [ok("opens")]);
    const memory: Record<string, number> = { "run-01/files/end-memory.json": 100 * MIB, "run-02/files/end-memory.json": 120 * MIB, "run-03/files/end-memory.json": 140 * MIB, "run-04/files/end-memory.json": 400 * MIB };
    const h = harness([{ run: r() }], memory);
    await runStability(options(4), h.deps);
    const report = JSON.parse([...h.written.entries()].find(([p]) => p.endsWith("/stability.json"))![1]) as { memory: Array<{ medianMiB: number }> };
    expect(report.memory[0]!.medianMiB).toBe(130);
  });
});
