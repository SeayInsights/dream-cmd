import { spawn, spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, describe, expect, it } from "vitest";

// Runs scripts/measure-memory.mjs against real idle processes. Windows only: the counters come from Windows.
const onWindows = process.platform === "win32";
const idle = "setInterval(() => {}, 1000)";
const started: number[] = [];

function startIdle(): number {
  const child = spawn(process.execPath, ["-e", idle], { stdio: "ignore" });
  started.push(child.pid!);
  return child.pid!;
}

afterEach(() => {
  for (const pid of started.splice(0)) spawnSync("taskkill", ["/T", "/F", "/PID", String(pid)], { stdio: "ignore" });
});

const measure = (...args: string[]) => spawnSync(process.execPath, ["scripts/measure-memory.mjs", ...args], { encoding: "utf8", timeout: 120_000 });

describe.skipIf(!onWindows)("scripts/measure-memory.mjs", () => {
  it("measures a running process: a report with the total and the target, and a file with every sample", () => {
    const pid = startIdle();
    const dir = mkdtempSync(join(tmpdir(), "measure-"));
    try {
      const out = join(dir, "run.json");
      const run = measure("--pid", String(pid), "--label", "an idle node", "--samples", "2", "--interval", "1", "--budget", "100000", "--out", out);
      expect(run.status).toBe(0);
      expect(run.stdout).toContain("an idle node");
      expect(run.stdout).toMatch(/Private working set across the tree \(median\): \d+\.\d MiB/);
      expect(run.stdout).toMatch(/under the 100000 MiB target/);
      const saved = JSON.parse(readFileSync(out, "utf8"));
      expect(saved.rootPid).toBe(pid);
      expect(saved.totals).toHaveLength(2);
      expect(saved.totals.every((n: number) => n > 1024 * 1024)).toBe(true);
      expect(saved.lastSample.members.map((p: { pid: number }) => p.pid)).toContain(pid);
      // what it adds up is the PRIVATE working set of the members: the last total is that sum, and is not the sum of
      // their working sets or of their private bytes
      const members = saved.lastSample.members as Array<{ privateWorkingSet: number; workingSet: number; privateBytes: number }>;
      const sum = (pick: (p: (typeof members)[number]) => number) => members.reduce((s, p) => s + pick(p), 0);
      expect(saved.totals.at(-1)).toBe(sum((p) => p.privateWorkingSet));
      expect(saved.totals.at(-1)).toBeLessThan(sum((p) => p.workingSet) * 0.85);
      expect(saved.totals.at(-1)).not.toBe(sum((p) => p.privateBytes));
      // every sample's own checks are kept, and this clean run had none to report
      expect(saved.perSample).toHaveLength(2);
      for (const sample of saved.perSample) {
        expect(sample.incomplete).toEqual([]);
        expect(sample.strays).toEqual([]);
        expect(sample.processes).toBeGreaterThanOrEqual(1);
      }
      expect(run.stdout).toMatch(/All 2 samples checked: no stray process and no member without a figure/);
      // a real measurement says it read the machine
      expect(run.stdout).toMatch(/Process table: read from the machine\./);
      expect(saved.source).toBe("machine");
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  }, 180_000);

  it("exits 3, saying over, when the total is not under the budget", () => {
    const pid = startIdle();
    const run = measure("--pid", String(pid), "--samples", "1", "--budget", "0.001");
    expect(run.status).toBe(3);
    expect(run.stdout).toMatch(/OVER the 0\.001 MiB target/);
  }, 120_000);

  it("refuses a program name that two running processes share, naming both, rather than choose one", () => {
    const first = startIdle();
    const second = startIdle();
    const run = measure("--exe", "node.exe", "--samples", "1");
    expect(run.status).toBe(2);
    expect(run.stderr).toContain(String(first));
    expect(run.stderr).toContain(String(second));
    expect(run.stdout).toBe("");
  }, 120_000);

  it("fails, exit 2, for a pid that is not running", () => {
    const run = measure("--pid", "4000000", "--samples", "1");
    expect(run.status).toBe(2);
    expect(run.stderr).toMatch(/4000000/);
  }, 120_000);

  it("fails on a bad command line: both a pid and a name, neither, an unknown option, a non-number", () => {
    for (const args of [["--pid", "1", "--exe", "x.exe"], [], ["--pid", "1", "--bogus", "1"], ["--pid", "abc"], ["--pid", "1", "--samples", "0"]]) {
      const run = measure(...args);
      expect(run.status, args.join(" ")).toBe(2);
      expect(run.stderr).toMatch(/usage|must be|unknown|exactly one/i);
    }
  }, 120_000);
});
