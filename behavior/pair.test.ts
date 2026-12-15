// The pair script's rules, tested with every outside effect replaced by a recording stand-in: it refuses to start low on
// disk, builds both commits against one shared Cargo target folder and keeps each build's exe, and leaves no worktree
// behind whether the pair worked or not.
import { describe, expect, it } from "vitest";
import { runPair, type PairDeps, type PairOptions } from "./lib/pair.ts";
import { parsePairArgs } from "./pair.ts";

const GB = 1024 ** 3;

function harness(overrides: Partial<PairDeps> = {}, free: number[] = [50 * GB, 49 * GB]) {
  const calls: string[] = [];
  const builds: Array<{ dir: string; targetDir: string }> = [];
  const existing = new Set<string>();
  let freeReads = 0;
  const deps: PairDeps = {
    revParse: (_repo, ref) => (ref === "main" ? "aaaaaaa1" : "bbbbbbb2"),
    freeBytes() {
      calls.push("free");
      return free[Math.min(freeReads++, free.length - 1)]!;
    },
    exists: (path) => existing.has(path),
    git(args) {
      calls.push(`git ${args.join(" ")}`);
      if (args[0] === "worktree" && args[1] === "add") existing.add(args[args.length - 2]!);
      if (args[0] === "worktree" && args[1] === "remove") existing.delete(args[args.length - 1]!);
    },
    install: (dir) => void calls.push(`install ${dir}`),
    build(dir, targetDir) {
      calls.push(`build ${dir}`);
      builds.push({ dir, targetDir });
    },
    removeDir(path) {
      calls.push(`rmdir ${path}`);
      existing.delete(path);
    },
    clearBuild: (targetDir) => void calls.push(`clear ${targetDir}`),
    copyBuild: (targetDir, to) => void calls.push(`copy ${targetDir} -> ${to}`),
    run: async (exe, out, sha) => void calls.push(`run ${exe} ${out} ${sha}`),
    prepare: (side, dir) => void calls.push(`prepare ${side} ${dir}`),
    ...overrides
  };
  return { deps, calls, builds, existing };
}

const options: PairOptions = {
  repo: "R:/repo",
  base: "main",
  candidate: "feature",
  workRoot: "W:/pair",
  out: "O:/out",
  targetDir: "T:/target",
  minFreeBytes: 20 * GB
};

describe("runPair", () => {
  it("refuses to start when the free disk is below the threshold, before it touches anything", async () => {
    const { deps, calls } = harness({}, [10 * GB]);
    await expect(runPair(options, deps)).rejects.toThrow(/free disk/i);
    expect(calls.filter((c) => c !== "free")).toEqual([]);
  });

  it("says in the refusal how much is free and how much is needed", async () => {
    const { deps } = harness({}, [10 * GB]);
    await expect(runPair(options, deps)).rejects.toThrow(/10(\.0)? GB.*20(\.0)? GB/s);
  });

  it("builds both commits against the one shared target folder and keeps each build's exe under its own name", async () => {
    const { deps, calls, builds } = harness();
    const result = await runPair(options, deps);
    expect(builds.map((b) => b.targetDir)).toEqual(["T:/target", "T:/target"]);
    expect(builds[0]!.dir).not.toBe(builds[1]!.dir);
    expect(result.base.exe).not.toBe(result.candidate.exe);
    expect(calls.filter((c) => c.startsWith("copy "))).toHaveLength(2);
    // the second build overwrites the first in a shared target folder, so the first exe is copied out before it
    const firstCopy = calls.findIndex((c) => c.startsWith("copy "));
    const secondBuild = calls.findIndex((c, i) => c.startsWith("build ") && i > calls.findIndex((x) => x.startsWith("build ")));
    expect(firstCopy).toBeGreaterThan(-1);
    expect(firstCopy).toBeLessThan(secondBuild);
  });

  it("copies each exe from the shared target folder, right after that side's own build and before the next side is built", async () => {
    const { deps, calls } = harness();
    await runPair(options, deps);
    expect(calls.filter((c) => c.startsWith("build ") || c.startsWith("copy "))).toEqual([
      "build W:/pair/base",
      "copy T:/target -> W:/pair/base.exe",
      "build W:/pair/candidate",
      "copy T:/target -> W:/pair/candidate.exe"
    ]);
  });

  // a build that exits 0 without relinking would leave the earlier exe in the shared folder, and it would be copied out
  // under the new commit's name
  it("clears the shared folder's exe before each build, so an exe left by an earlier build is never copied as this one's", async () => {
    const { deps, calls } = harness();
    await runPair(options, deps);
    expect(calls.filter((c) => c.startsWith("clear ") || c.startsWith("build "))).toEqual([
      "clear T:/target",
      "build W:/pair/base",
      "clear T:/target",
      "build W:/pair/candidate"
    ]);
  });

  it("cleans up the folder when git worktree add itself fails after making it", async () => {
    const existing = new Set<string>();
    const removed: string[] = [];
    const { deps } = harness({
      exists: (path) => existing.has(path),
      git(args) {
        if (args[0] === "worktree" && args[1] === "add") {
          existing.add(args[args.length - 2]!);
          throw new Error("checkout failed: filename too long");
        }
        if (args[0] === "worktree" && args[1] === "remove") {
          removed.push(args[args.length - 1]!);
          existing.delete(args[args.length - 1]!);
        }
      }
    });
    await expect(runPair(options, deps)).rejects.toThrow(/filename too long/);
    expect(removed).toEqual(["W:/pair/base"]);
    expect(existing.size).toBe(0);
  });

  it("runs each side from its own exe into its own folder: the base's run is never written over the candidate's", async () => {
    const { deps, calls } = harness();
    await runPair(options, deps);
    expect(calls.filter((c) => c.startsWith("run "))).toEqual([
      "run W:/pair/base.exe O:/out/base aaaaaaa1",
      "run W:/pair/candidate.exe O:/out/candidate bbbbbbb2"
    ]);
  });

  it("checks each worktree out at the sha it recorded, not at the ref, so a branch that moves cannot make the report name a commit that was not built", async () => {
    const { deps, calls } = harness();
    await runPair(options, deps);
    const adds = calls.filter((c) => c.startsWith("git worktree add"));
    expect(adds).toEqual(["git worktree add --detach W:/pair/base aaaaaaa1", "git worktree add --detach W:/pair/candidate bbbbbbb2"]);
  });

  it("runs the base and then the candidate, one after the other, each from the sha it was built from", async () => {
    const { deps, calls } = harness();
    const result = await runPair(options, deps);
    const runs = calls.filter((c) => c.startsWith("run "));
    expect(runs).toHaveLength(2);
    expect(runs[0]).toContain("aaaaaaa1");
    expect(runs[1]).toContain("bbbbbbb2");
    expect(result.base.sha).toBe("aaaaaaa1");
    expect(result.candidate.sha).toBe("bbbbbbb2");
    expect(result.base.out).not.toBe(result.candidate.out);
  });

  it("removes both worktrees when the pair worked, and does so before the runs (they are not needed after the builds)", async () => {
    const { deps, calls, existing } = harness();
    await runPair(options, deps);
    expect(existing.size).toBe(0);
    const lastRemove = calls.map((c, i) => [c, i] as const).filter(([c]) => c.startsWith("git worktree remove")).map(([, i]) => i);
    const firstRun = calls.findIndex((c) => c.startsWith("run "));
    expect(lastRemove).toHaveLength(2);
    expect(Math.max(...lastRemove)).toBeLessThan(firstRun);
  });

  it("leaves no worktree behind when the candidate's build fails, and says what failed", async () => {
    let built = 0;
    const { deps, existing } = harness({
      build() {
        built += 1;
        if (built === 2) throw new Error("rustc exited 101");
      }
    });
    await expect(runPair(options, deps)).rejects.toThrow(/rustc exited 101/);
    expect(existing.size).toBe(0);
  });

  // measured 2026-12-15: `git worktree remove --force` un-registered the worktree but Windows kept the folder (a file in
  // node_modules was in use), so the folder was left in the work root and the next pair refused to start
  it("removes the folder itself when git un-registers a worktree but leaves the folder on disk", async () => {
    const { deps, existing, calls } = harness({
      git(args) {
        calls.push(`git ${args.join(" ")}`);
        if (args[0] === "worktree" && args[1] === "add") existing.add(args[args.length - 2]!);
        // remove: the registration goes, the folder stays
      }
    });
    await runPair(options, deps);
    expect(existing.size).toBe(0);
    expect(calls.filter((c) => c.startsWith("rmdir "))).toEqual(["rmdir W:/pair/candidate", "rmdir W:/pair/base"]);
  });

  it("does not remove a folder git already removed", async () => {
    const { deps, calls } = harness();
    await runPair(options, deps);
    expect(calls.filter((c) => c.startsWith("rmdir "))).toEqual([]);
  });

  it("says so when a leftover folder cannot be removed, and still tries the other one", async () => {
    const tried: string[] = [];
    const { deps } = harness({
      git(args) {
        if (args[0] === "worktree" && args[1] === "add") void 0;
      },
      removeDir(path) {
        tried.push(path);
        if (tried.length === 1) throw new Error("EBUSY");
      },
      exists: () => false
    });
    // exists says no before the start, then the folders look present at the cleanup: model that with a counter
    let reads = 0;
    deps.exists = () => reads++ >= 2;
    await expect(runPair(options, deps)).rejects.toThrow(/could not remove the folder W:\/pair\/candidate[\s\S]*EBUSY/);
    expect(tried).toHaveLength(2);
  });

  it("leaves no worktree behind when the install fails on the first commit", async () => {
    const { deps, existing } = harness({
      install() {
        throw new Error("npm ci failed");
      }
    });
    await expect(runPair(options, deps)).rejects.toThrow(/npm ci failed/);
    expect(existing.size).toBe(0);
  });

  it("still removes the other worktree when removing one fails, and reports both problems", async () => {
    const removes: string[] = [];
    const existing = new Set<string>();
    const { deps } = harness({
      build() {
        throw new Error("build broke");
      },
      exists: (path) => existing.has(path),
      git(args) {
        if (args[0] === "worktree" && args[1] === "add") existing.add(args[args.length - 2]!);
        if (args[0] === "worktree" && args[1] === "remove") {
          removes.push(args[args.length - 1]!);
          if (removes.length === 1) throw new Error("locked");
          existing.delete(args[args.length - 1]!);
        }
      }
    });
    await expect(runPair(options, deps)).rejects.toThrow(/build broke[\s\S]*locked/);
    // the build failed on the first commit, so only one worktree was made; a second remove is not attempted for a
    // worktree that was never added
    expect(removes).toHaveLength(1);
    expect(existing.size).toBe(1);
  });

  it("keeps removing the remaining worktrees when removing the first one fails", async () => {
    let built = 0;
    const removes: string[] = [];
    const existing = new Set<string>();
    const { deps } = harness({
      build() {
        built += 1;
        if (built === 2) throw new Error("rustc exited 101");
      },
      exists: (path) => existing.has(path),
      git(args) {
        if (args[0] === "worktree" && args[1] === "add") existing.add(args[args.length - 2]!);
        if (args[0] === "worktree" && args[1] === "remove") {
          removes.push(args[args.length - 1]!);
          if (removes.length === 1) throw new Error("locked");
          existing.delete(args[args.length - 1]!);
        }
      }
    });
    await expect(runPair(options, deps)).rejects.toThrow(/rustc exited 101[\s\S]*locked/);
    // both worktrees exist (the candidate's build failed), the candidate's removal fails first, the base's is still tried
    expect(removes).toEqual(["W:/pair/candidate", "W:/pair/base"]);
    expect([...existing]).toEqual(["W:/pair/candidate"]);
  });

  it("leaves no worktree behind when a run fails", async () => {
    const { deps, existing } = harness({
      run: async () => {
        throw new Error("the window never opened");
      }
    });
    await expect(runPair(options, deps)).rejects.toThrow(/window never opened/);
    expect(existing.size).toBe(0);
  });

  it("refuses to reuse a worktree folder that already exists, without removing it", async () => {
    const { deps, calls, existing } = harness();
    existing.add("W:/pair/base");
    await expect(runPair(options, deps)).rejects.toThrow(/already exists/);
    expect(calls.filter((c) => c.startsWith("git worktree remove"))).toEqual([]);
    expect(existing.has("W:/pair/base")).toBe(true);
  });

  it("lets the caller change a worktree after it is checked out and before anything is installed or built, for a named side", async () => {
    const { deps, calls } = harness();
    await runPair(options, deps);
    for (const side of ["base", "candidate"]) {
      const dir = `W:/pair/${side}`;
      const at = (text: string) => calls.findIndex((c) => c.includes(text));
      const order = [at(`git worktree add --detach ${dir}`), at(`prepare ${side} ${dir}`), at(`install ${dir}`), at(`build ${dir}`), at(`copy T:/target -> ${dir}.exe`)];
      expect(order.every((i) => i >= 0)).toBe(true);
      expect(order).toEqual([...order].sort((x, y) => x - y));
    }
  });

  it("leaves no worktree behind when the preparation fails", async () => {
    const { deps, existing } = harness({
      prepare() {
        throw new Error("the patch does not apply");
      }
    });
    await expect(runPair(options, deps)).rejects.toThrow(/patch does not apply/);
    expect(existing.size).toBe(0);
  });

  it("starts when the free disk is exactly the threshold, and refuses one byte under it", async () => {
    await expect(runPair(options, harness({}, [20 * GB, 20 * GB]).deps)).resolves.toBeDefined();
    await expect(runPair(options, harness({}, [20 * GB - 1]).deps)).rejects.toThrow(/free disk/i);
  });

  it("reads the free disk after the runs, so what the runs wrote is counted as used", async () => {
    const { deps, calls } = harness();
    await runPair(options, deps);
    const lastRun = calls.map((c, i) => [c, i] as const).filter(([c]) => c.startsWith("run ")).map(([, i]) => i).pop()!;
    expect(calls.lastIndexOf("free")).toBeGreaterThan(lastRun);
  });

  it("records the free disk before and after, and the difference as used", async () => {
    const { deps } = harness({}, [50 * GB, 44 * GB]);
    const result = await runPair(options, deps);
    expect(result.disk).toEqual({ freeBeforeBytes: 50 * GB, freeAfterBytes: 44 * GB, usedBytes: 6 * GB });
  });

  it("does not make the base and the candidate the same ref by accident: both are named in the result", async () => {
    const { deps } = harness();
    const result = await runPair(options, deps);
    expect(result.base.ref).toBe("main");
    expect(result.candidate.ref).toBe("feature");
  });
});

describe("parsePairArgs", () => {
  it("needs a base, a candidate and an out folder, and says which is missing", () => {
    expect(() => parsePairArgs(["--candidate", "b", "--out", "o"])).toThrow(/--base/);
    expect(() => parsePairArgs(["--base", "a", "--out", "o"])).toThrow(/--candidate/);
    expect(() => parsePairArgs(["--base", "a", "--candidate", "b"])).toThrow(/--out/);
  });

  it("refuses an option it does not know and a value that is missing", () => {
    expect(() => parsePairArgs(["--base", "a", "--candidate", "b", "--out", "o", "--frobnicate", "1"])).toThrow(/unknown option/);
    expect(() => parsePairArgs(["--base", "a", "--candidate", "b", "--out"])).toThrow(/needs a value/);
  });

  it("refuses an option followed by another option, naming the first, and a free-disk figure that is not a number", () => {
    expect(() => parsePairArgs(["--base", "--candidate", "b", "--out", "o"])).toThrow(/--base needs a value/);
    expect(() => parsePairArgs(["--base", "a", "--candidate", "b", "--out", "o", "--min-free-gb", "lots"])).toThrow(/--min-free-gb must be a number/);
  });

  it("starts with 20 GB required, all scenarios, no tolerance, and the shared target folder inside the work root", () => {
    const a = parsePairArgs(["--base", "a", "--candidate", "b", "--out", "o", "--work-root", "W:/w"], "R:/repo");
    expect(a.minFreeGb).toBe(20);
    expect(a.scenarios).toEqual(["files", "changes", "audit"]);
    expect(a.maxDiffPixels).toBe(0);
    expect(a.port).toBe(9222);
    expect(a.targetDir.replace(/\\/g, "/")).toMatch(/w\/target$/);
  });

  it("refuses a scenario that does not exist", () => {
    expect(() => parsePairArgs(["--base", "a", "--candidate", "b", "--out", "o", "--scenarios", "files,nope"])).toThrow(/no scenario "nope"/);
  });
});

