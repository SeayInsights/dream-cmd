// The pair script's rules, tested with every outside effect replaced by a recording stand-in: it refuses to start low on
// disk, builds both commits against one shared Cargo target folder and keeps each build's exe, and leaves no worktree
// behind whether the pair worked or not.
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync, realpathSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, beforeEach, describe, expect, it } from "vitest";
import { runPair, type PairDeps, type PairOptions } from "./lib/pair.ts";
import { BEHAVIOR_IDENTIFIER, childEnvironment, launchEnvironment, startApp, webViewArguments } from "./lib/app.ts";
import { commandEnvironment, parsePairArgs, realDeps, sh } from "./pair.ts";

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

describe("what the commit under test is given of the developer's environment", () => {
  // The names are the ones present on this machine on 2026-12-15 or the ones every CI and cloud tool uses.
  const secrets = ["GITHUB_TOKEN", "GH_TOKEN", "NPM_TOKEN", "NODE_AUTH_TOKEN", "CARGO_REGISTRY_TOKEN", "CLAUDE_CODE_MESSAGING_TOKEN", "ANTHROPIC_API_KEY", "OPENAI_API_KEY", "AWS_ACCESS_KEY_ID", "AWS_SECRET_ACCESS_KEY", "AWS_SESSION_TOKEN", "AZURE_CLIENT_SECRET", "GOOGLE_APPLICATION_CREDENTIALS", "MY_SERVICE_PASSWORD", "DB_PASSWD", "SIGNING_PRIVATE_KEY", "SSH_AUTH_SOCK", "github_token", "AWS_REGION", "ANTHROPIC_BASE_URL", "CLAUDE_CODE_ENTRYPOINT", "AZURE_TENANT_ID", "OPENAI_ORG_ID", "Aws_Profile", "STRIPE_API_KEY", "STRIPEAPIKEY", "GCP_ACCESS_KEY", "GCPACCESSKEY", "SIGNINGPRIVATEKEY", "signing_privatekey"];
  const ordinary = ["PATH", "Path", "SystemRoot", "ComSpec", "TEMP", "TMP", "USERPROFILE", "HOME", "APPDATA", "LOCALAPPDATA", "ProgramFiles(x86)", "NUMBER_OF_PROCESSORS", "PROCESSOR_ARCHITECTURE", "CARGO_HOME", "RUSTUP_HOME", "CARGO_TARGET_DIR", "KEYBOARD_LAYOUT", "TERM_PROGRAM", "OneDriveConsumer", "CAWS_HOME", "MYAWS_X", "NOTANTHROPIC_X"];
  const env = Object.fromEntries([...secrets, ...ordinary].map((k) => [k, `value of ${k}`]));

  it("drops every variable that carries a credential and keeps the ones a build needs", () => {
    const kept = childEnvironment(env);
    for (const name of secrets) expect(kept, name).not.toHaveProperty(name);
    for (const name of ordinary) expect(kept[name], name).toBe(`value of ${name}`);
  });

  it("does not change the environment it was given", () => {
    // a fresh object each time: the one shared above may already have been through another test
    const given = Object.fromEntries([...secrets, ...ordinary].map((k) => [k, `value of ${k}`]));
    const before = { ...given };
    childEnvironment(given);
    expect(given).toEqual(before);
    // and one that cannot be changed at all, so a function that tried would throw
    expect(() => childEnvironment(Object.freeze({ ...before }))).not.toThrow();
    expect(() => commandEnvironment({ A: "1" }, Object.freeze({ ...before }))).not.toThrow();
  });

  it("gives the build its own variables on top of the cleaned environment, and a build variable wins", () => {
    const run = commandEnvironment({ CARGO_TARGET_DIR: "T:/target", PATH: "mine" }, env);
    expect(run.CARGO_TARGET_DIR).toBe("T:/target");
    expect(run.PATH).toBe("mine");
    expect(run.USERPROFILE).toBe("value of USERPROFILE");
    for (const name of secrets) expect(run, name).not.toHaveProperty(name);
  });

  it("starts the app with the debugging port and the cleaned environment, and nothing else added", () => {
    const launch = launchEnvironment(9333, env);
    expect(launch.WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS).toBe(webViewArguments(9333));
    expect(launch.USERPROFILE).toBe("value of USERPROFILE");
    for (const name of secrets) expect(launch, name).not.toHaveProperty(name);
    expect(Object.keys(launch).length).toBe(Object.keys(childEnvironment(env)).length + 1);
  });
});

describe("the commands and the app really are started with the cleaned environment", () => {
  const withSecret = (name: string, value: string, body: () => void) => {
    const had = process.env[name];
    process.env[name] = value;
    try {
      body();
    } finally {
      if (had === undefined) delete process.env[name];
      else process.env[name] = had;
    }
  };

  it("runs a build command with this environment minus its credentials, and the variables the build asks for", () => {
    withSecret("BEHAVIOR_TEST_API_TOKEN", "do-not-pass", () => {
      let seen: NodeJS.ProcessEnv | undefined;
      const out = sh("npm", ["ci"], "W:/wt", { CARGO_TARGET_DIR: "T:/t" }, ((_c: string, _a: string[], options: { env?: NodeJS.ProcessEnv }) => {
        seen = options.env;
        return { status: 0, stdout: " done \n", stderr: "" };
      }) as never);
      expect(out).toBe("done");
      expect(seen).toBeDefined();
      expect(seen).not.toHaveProperty("BEHAVIOR_TEST_API_TOKEN");
      expect(seen!.CARGO_TARGET_DIR).toBe("T:/t");
      expect(Object.keys(seen!).length).toBeGreaterThan(3);
    });
  });

  it("cleans the environment of a command that was given no variables of its own, git included", () => {
    withSecret("BEHAVIOR_TEST_SECRET_VALUE", "do-not-pass", () => {
      let seen: NodeJS.ProcessEnv | undefined;
      sh("git", ["rev-parse", "HEAD"], "R:/repo", undefined, ((_c: string, _a: string[], options: { env?: NodeJS.ProcessEnv }) => {
        seen = options.env;
        return { status: 0, stdout: "abc\n", stderr: "" };
      }) as never);
      expect(seen).not.toHaveProperty("BEHAVIOR_TEST_SECRET_VALUE");
    });
  });

  it("hands the runner the command, the arguments and the folder it was given, and the environment", () => {
    let seen: { command: string; args: string[]; cwd?: string } | undefined;
    sh("npm", ["ci", "--ignore-scripts"], "W:/wt", undefined, ((command: string, args: string[], options: { cwd?: string }) => {
      seen = { command, args, cwd: options.cwd };
      return { status: 0, stdout: "", stderr: "" };
    }) as never);
    expect(seen).toEqual({ command: "npm", args: ["ci", "--ignore-scripts"], cwd: "W:/wt" });
  });

  it("really runs the command it is given, in the folder it is given, when no runner is passed", () => {
    const dir = mkdtempSync(join(tmpdir(), "behavior-sh-test-"));
    try {
      sh("git", ["init", "-q"], dir);
      const top = sh("git", ["rev-parse", "--show-toplevel"], dir);
      expect(top.replace(/\\/g, "/").toLowerCase()).toBe(realpathSync.native(dir).replace(/\\/g, "/").toLowerCase()); // git says the long name of a folder the runner spells with an 8.3 short one
      expect(sh("git", ["--version"], dir)).toMatch(/^git version /);
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  it("still says what a failed command printed, last lines only", () => {
    const failing = (() => ({ status: 3, stdout: "", stderr: Array.from({ length: 10 }, (_, i) => `line ${i}`).join("\n") })) as never;
    expect(() => sh("npm", ["ci"], "W:/wt", undefined, failing)).toThrow(/npm ci exited 3: line 4\nline 5\nline 6\nline 7\nline 8\nline 9$/);
  });

  it("starts the app with the debugging port it was given, whatever the developer has set for the webview's arguments", () => {
    const launch = launchEnvironment(9333, { PATH: "p", WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: "--remote-debugging-port=1 --user-data-dir=C:/real" });
    expect(launch.WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS).toBe(webViewArguments(9333));
    expect(launch.PATH).toBe("p");
  });

  it("starts the app with the debugging port and without the credentials", () => {
    let seen: NodeJS.ProcessEnv | undefined;
    let started: { exe: string; args: string[] } | undefined;
    const fake = ((exe: string, args: string[], options: { env?: NodeJS.ProcessEnv }) => {
      seen = options.env;
      started = { exe, args };
      return { pid: 4242 };
    }) as never;
    const app = startApp({ exe: "a.exe", port: 9333 }, fake, { PATH: "p", GITHUB_TOKEN: "x", ANTHROPIC_API_KEY: "y" });
    expect(app.pid).toBe(4242);
    expect(started).toEqual({ exe: "a.exe", args: [] });
    expect(seen).toEqual({ PATH: "p", WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: webViewArguments(9333) });
  });

  it("says so when the app could not be started", () => {
    expect(() => startApp({ exe: "a.exe", port: 9333 }, (() => ({ pid: undefined })) as never, {})).toThrow("could not start a.exe");
  });
});

describe("the port the pair is given", () => {
  const base = ["--base", "a", "--candidate", "b", "--out", "o"];
  it("is a whole number from 1 to 65535, as it is for a single run", () => {
    for (const bad of ["0", "-1", "65536", "92.5", "nine"]) expect(() => parsePairArgs([...base, "--port", bad]), bad).toThrow(/--port must be a whole number from 1 to 65535/);
    expect(parsePairArgs([...base, "--port", "1"]).port).toBe(1);
    expect(parsePairArgs([...base, "--port", "65535"]).port).toBe(65535);
    expect(parsePairArgs(base).port).toBe(9222);
  });

  it("is not read from the front of a longer string: 9222abc is refused, not taken for 9222", () => {
    for (const bad of ["9222abc", "12px", ""]) expect(() => parsePairArgs([...base, "--port", bad]), JSON.stringify(bad)).toThrow(/--port must be a whole number from 1 to 65535/);
  });
});

describe("what the pair really does, with its commands and its runner replaced", () => {
  let scratch = "";
  beforeEach(() => {
    scratch = mkdtempSync(join(tmpdir(), "behavior-pair-wiring-"));
  });
  afterEach(() => {
    rmSync(scratch, { recursive: true, force: true });
  });

  const args = parsePairArgs(["--base", "a", "--candidate", "b", "--out", "o", "--port", "9333", "--scenarios", "files,audit"], "R:/repo");
  function wired() {
    const shCalls: Array<{ command: string; args: string[]; cwd: string; env?: Record<string, string | undefined> }> = [];
    const runs: unknown[] = [];
    const io = {
      sh: (command: string, a: string[], cwd: string, env?: Record<string, string | undefined>) => {
        shCalls.push({ command, args: a, cwd, env });
        return "abc123";
      },
      runBuild: async (o: unknown) => {
        runs.push(o);
        return { run: {}, failed: [], leftover: [] };
      }
    };
    return { deps: realDeps(args, io as never), shCalls, runs };
  }

  it("waits for the run to finish before it says it is done, and passes on its failure", async () => {
    const finished: string[] = [];
    const slow = {
      sh: () => "abc",
      runBuild: async () => {
        await new Promise((resolve) => setTimeout(resolve, 20));
        finished.push("run");
        return { run: {}, failed: [], leftover: [] };
      }
    };
    await realDeps(args, slow as never).run("a.exe", "O", "abc");
    expect(finished).toEqual(["run"]);
    const failing = { sh: () => "abc", runBuild: async () => { await new Promise((resolve) => setTimeout(resolve, 5)); throw new Error("the run blew up"); } };
    await expect(realDeps(args, failing as never).run("a.exe", "O", "abc")).rejects.toThrow("the run blew up");
  });

  it("asks git for the commit a ref names, in the repo it was given", () => {
    const w = wired();
    expect(w.deps.revParse("R:/repo", "main")).toBe("abc123");
    expect(w.shCalls).toEqual([{ command: "git", args: ["rev-parse", "--verify", "main^{commit}"], cwd: "R:/repo", env: undefined }]);
  });

  it("runs git, npm ci and the build where it is told to", () => {
    const w = wired();
    w.deps.git(["worktree", "add", "W:/wt", "abc"], "R:/repo");
    w.deps.install("W:/wt");
    expect(w.shCalls.map((c) => [c.command, c.args, c.cwd])).toEqual([
      ["git", ["worktree", "add", "W:/wt", "abc"], "R:/repo"],
      ["npm", ["ci"], "W:/wt"]
    ]);
  });

  it("builds with the harness's own config from this checkout, into the shared target folder, without bundling", () => {
    const w = wired();
    w.deps.build("W:/wt", "T:/target");
    const call = w.shCalls[0]!;
    expect(call.command).toBe("npx");
    expect(call.args.slice(0, 4)).toEqual(["tauri", "build", "--no-bundle", "--config"]);
    expect(call.args[4]).toBe(`"${join(import.meta.dirname, "tauri.behavior.conf.json")}"`);
    expect(call.cwd).toBe("W:/wt");
    expect(call.env).toEqual({ CARGO_TARGET_DIR: "T:/target" });
  });

  it("runs a build through the runner under the harness identifier, with the port, the scenarios and the commit it was given", async () => {
    const w = wired();
    await w.deps.run("C:/x/base.exe", "O:/out/base", "abc123");
    expect(w.runs).toEqual([{ exe: "C:/x/base.exe", out: "O:/out/base", identifier: BEHAVIOR_IDENTIFIER, port: 9333, scenarios: ["files", "audit"], sha: "abc123", keepWork: false, runs: 1 }]);
  });

  it("deletes the exe an earlier build left in the shared folder, and nothing else, and does not mind there being none", () => {
    const w = wired();
    mkdirSync(join(scratch, "release"), { recursive: true });
    writeFileSync(join(scratch, "release", "dream-command.exe"), "old");
    writeFileSync(join(scratch, "release", "other.txt"), "keep");
    w.deps.clearBuild!(scratch);
    expect(existsSync(join(scratch, "release", "dream-command.exe"))).toBe(false);
    expect(readFileSync(join(scratch, "release", "other.txt"), "utf8")).toBe("keep");
    expect(() => w.deps.clearBuild!(scratch)).not.toThrow();
  });

  it("copies the build's exe out of the shared folder, and says so when the build made none", () => {
    const w = wired();
    mkdirSync(join(scratch, "release"), { recursive: true });
    expect(() => w.deps.copyBuild(scratch, join(scratch, "base.exe"))).toThrow(/the build made no .*dream-command\.exe/);
    writeFileSync(join(scratch, "release", "dream-command.exe"), "the build");
    w.deps.copyBuild(scratch, join(scratch, "base.exe"));
    expect(readFileSync(join(scratch, "base.exe"), "utf8")).toBe("the build");
  });

  it("measures free space in a folder it creates, and removes a folder with what is in it", () => {
    const w = wired();
    expect(w.deps.freeBytes(join(scratch, "made", "here"))).toBeGreaterThan(0);
    expect(existsSync(join(scratch, "made", "here"))).toBe(true);
    writeFileSync(join(scratch, "made", "here", "f.txt"), "x");
    expect(w.deps.exists(join(scratch, "made"))).toBe(true);
    w.deps.removeDir(join(scratch, "made"));
    expect(w.deps.exists(join(scratch, "made"))).toBe(false);
  });
});
