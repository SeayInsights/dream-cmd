import { spawn, spawnSync } from "node:child_process";
import { describe, expect, it } from "vitest";
import { collectProcesses } from "./collectProcesses";
import { selectTree, summarize } from "./memoryMeasure";

// These run against the real process table, so they are Windows only: the counters come from Windows.
const onWindows = process.platform === "win32";

describe.skipIf(!onWindows)("collectProcesses, against the real process table", () => {
  it("sees this very process with its name, its parent and a memory figure it can add up", () => {
    const all = collectProcesses();
    const me = all.find((p) => p.pid === process.pid);
    expect(me).toBeDefined();
    expect(me!.name.toLowerCase()).toContain("node");
    expect(me!.ppid).toBe(process.ppid);
    expect(me!.privateWorkingSet).toBeGreaterThan(1024 * 1024);
    expect(me!.commandLine).not.toBe("");
  }, 60_000);

  it("reads each counter into its own field: working set and private bytes agree with independent sources, and the private working set is neither", () => {
    // Two figures here come from outside the collector: Node's rss is the working set on Windows, and Get-Process
    // reports the private bytes. The private working set has no second source, so it is pinned by exclusion: strictly
    // below the working set (a node process shares its DLL pages) and not near either of the other two.
    const MIB = 1024 * 1024;
    const before = process.memoryUsage().rss;
    const me = collectProcesses().find((p) => p.pid === process.pid)!;
    const after = process.memoryUsage().rss;
    const ps = spawnSync("powershell.exe", ["-NoProfile", "-Command", `(Get-Process -Id ${process.pid}).PrivateMemorySize64`], { encoding: "utf8" });
    const privateBytesElsewhere = Number(ps.stdout.trim());
    expect(Number.isFinite(privateBytesElsewhere) && privateBytesElsewhere > 0).toBe(true);

    expect(me.workingSet!).toBeGreaterThan(Math.min(before, after) * 0.85);
    expect(me.workingSet!).toBeLessThan(Math.max(before, after) * 1.15);
    expect(me.privateBytes!).toBeGreaterThan(privateBytesElsewhere * 0.85);
    expect(me.privateBytes!).toBeLessThan(privateBytesElsewhere * 1.15);

    expect(me.privateWorkingSet!).toBeLessThan(me.workingSet! * 0.85);
    expect(Math.abs(me.privateWorkingSet! - me.privateBytes!)).toBeGreaterThan(0.05 * me.privateBytes!);
    expect(me.privateWorkingSet!).toBeGreaterThan(5 * MIB);
  }, 60_000);

  // psutil's `uss` (unique set size) is a second, independent source for the private working set. It is not a dependency
  // of this repository: the test runs where Python and psutil are installed and says so when it is skipped.
  const havePsutil = onWindows && spawnSync("python", ["-c", "import psutil"], { stdio: "ignore" }).status === 0;
  it.skipIf(!havePsutil)("agrees with psutil's unique set size for the private working set of an idle process, within 10%", async () => {
    const idle = spawn(process.execPath, ["-e", "setInterval(() => {}, 1000)"], { stdio: "ignore" });
    try {
      await new Promise((resolve) => setTimeout(resolve, 1500));
      const mine = collectProcesses().find((p) => p.pid === idle.pid)!.privateWorkingSet!;
      const out = spawnSync("python", ["-c", `import psutil; print(psutil.Process(${idle.pid}).memory_full_info().uss)`], { encoding: "utf8" });
      const uss = Number(out.stdout.trim());
      expect(Number.isFinite(uss) && uss > 0).toBe(true);
      expect(mine).toBeGreaterThan(uss * 0.9);
      expect(mine).toBeLessThan(uss * 1.1);
    } finally {
      spawnSync("taskkill", ["/T", "/F", "/PID", String(idle.pid)], { stdio: "ignore" });
    }
  }, 60_000);

  it("finds a child process, and a grandchild, under a root, and adds their memory", async () => {
    // a node process that starts a node process that starts a node process, all idle until killed
    const grand = "setInterval(() => {}, 1000)";
    const child = `require('node:child_process').spawn(process.execPath, ['-e', ${JSON.stringify(grand)}], { stdio: 'ignore' }); setInterval(() => {}, 1000)`;
    const root = `require('node:child_process').spawn(process.execPath, ['-e', ${JSON.stringify(child)}], { stdio: 'ignore' }); setInterval(() => {}, 1000)`;
    const started = spawn(process.execPath, ["-e", root], { stdio: "ignore" });
    try {
      // the children take a moment to start: read again until all three are there, or give up
      let members = selectTree(collectProcesses(), started.pid!).members;
      for (let attempt = 0; attempt < 20 && members.length < 3; attempt++) {
        await new Promise((resolve) => setTimeout(resolve, 500));
        members = selectTree(collectProcesses(), started.pid!).members;
      }
      expect(members).toHaveLength(3);
      const summary = summarize(members, started.pid!);
      expect(summary.count).toBe(3);
      expect(summary.incomplete).toEqual([]);
      expect(summary.privateWorkingSet).toBe(members.reduce((sum, p) => sum + (p.privateWorkingSet ?? 0), 0));
      expect(summary.privateWorkingSet).toBeGreaterThan(3 * 1024 * 1024);
    } finally {
      spawnSync("taskkill", ["/T", "/F", "/PID", String(started.pid)], { stdio: "ignore" });
    }
  }, 120_000);

  it("does not count a process that is not under the root", () => {
    const all = collectProcesses();
    const { members } = selectTree(all, process.pid);
    expect(members.map((p) => p.pid)).toContain(process.pid);
    expect(members.map((p) => p.pid)).not.toContain(process.ppid);
  }, 60_000);
});
