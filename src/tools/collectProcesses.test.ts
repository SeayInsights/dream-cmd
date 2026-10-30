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
