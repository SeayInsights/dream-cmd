// Builds a base and a candidate commit, runs both through the scenarios, compares them, and writes the report.
//
//   node behavior/pair.ts --base <ref> --candidate <ref> --out <folder>
//        [--repo <path>] [--work-root <folder>] [--target-dir <folder>] [--min-free-gb 20] [--scenarios files,audit]
//        [--masks <json>] [--max-diff-pixels 0]
//
// Writes <out>/base and <out>/candidate (one run each), <out>/compare.json, <out>/report.md and <out>/pair.json (the disk
// used). Exit 0 when something was compared and nothing changed, 1 when something did, 2 when the pair could not be made
// or nothing was compared. Windows only.
import { spawnSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, readFileSync, rmSync, statfsSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { childEnvironment } from "./lib/app.ts";
import { compareBuilds, exitCodeFor, renderReport, type Rect } from "./lib/compare.ts";
import type { Run } from "./lib/evidence.ts";
import { runPair, type PairDeps } from "./lib/pair.ts";
import { loadInventory } from "./inventory.ts";
import { runBuild } from "./run.ts";
import { scenarioIds, type ScenarioId } from "./scenarios/index.ts";

const HERE = dirname(fileURLToPath(import.meta.url));
const GB = 1024 ** 3;

export interface PairArgs {
  repo: string;
  base: string;
  candidate: string;
  out: string;
  workRoot: string;
  targetDir: string;
  minFreeGb: number;
  scenarios: ScenarioId[];
  masks: string | null;
  maxDiffPixels: number;
  port: number;
}

export function parsePairArgs(argv: string[], cwd = process.cwd()): PairArgs {
  const values = new Map<string, string>();
  const known = new Set(["repo", "base", "candidate", "out", "work-root", "target-dir", "min-free-gb", "scenarios", "masks", "max-diff-pixels", "port"]);
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i]!;
    if (!arg.startsWith("--")) throw new Error(`unexpected argument ${arg}`);
    const name = arg.slice(2);
    if (!known.has(name)) throw new Error(`unknown option --${name}`);
    const value = argv[i + 1];
    if (value === undefined || value.startsWith("--")) throw new Error(`--${name} needs a value`);
    values.set(name, value);
    i += 1;
  }
  const base = values.get("base");
  const candidate = values.get("candidate");
  const out = values.get("out");
  if (!base) throw new Error("--base is required (a commit, branch or tag)");
  if (!candidate) throw new Error("--candidate is required (a commit, branch or tag)");
  if (!out) throw new Error("--out is required");
  const number = (name: string, fallback: number) => {
    const n = Number(values.get(name) ?? fallback);
    if (!Number.isFinite(n) || n < 0) throw new Error(`--${name} must be a number of at least 0`);
    return n;
  };
  const port = Number(values.get("port") ?? 9222);
  if (!Number.isInteger(port) || port < 1 || port > 65535) throw new Error("--port must be a whole number from 1 to 65535");
  const chosen = (values.get("scenarios") ?? scenarioIds.join(",")).split(",").map((s) => s.trim()).filter(Boolean);
  for (const id of chosen) if (!(scenarioIds as readonly string[]).includes(id)) throw new Error(`no scenario "${id}"; the scenarios are ${scenarioIds.join(", ")}`);
  const workRoot = resolve(values.get("work-root") ?? join(tmpdir(), "behavior-pair"));
  return {
    repo: resolve(values.get("repo") ?? cwd),
    base,
    candidate,
    out: resolve(out),
    workRoot,
    targetDir: resolve(values.get("target-dir") ?? join(workRoot, "target")),
    minFreeGb: number("min-free-gb", 20),
    scenarios: chosen as ScenarioId[],
    masks: values.get("masks") ?? null,
    maxDiffPixels: number("max-diff-pixels", 0),
    port
  };
}

/** What a command is run with: this environment without its credentials (the commit under test is built here), plus `extra`. */
export function commandEnvironment(extra: Record<string, string | undefined> = {}, base: Record<string, string | undefined> = process.env): Record<string, string | undefined> {
  return { ...childEnvironment(base), ...extra };
}

export function sh(command: string, args: string[], cwd: string, env?: NodeJS.ProcessEnv, run: typeof spawnSync = spawnSync): string {
  const result = run(command, args, { cwd, env: commandEnvironment(env), encoding: "utf8", shell: process.platform === "win32" && command !== "git", maxBuffer: 64 * 1024 * 1024 });
  if (result.status !== 0) throw new Error(`${command} ${args.join(" ")} exited ${result.status}: ${(result.stderr || result.stdout || "").trim().split("\n").slice(-6).join("\n")}`);
  return result.stdout.trim();
}

/** The commands and the runner the pair really uses; a test passes stand-ins to see what they are asked to do. */
export interface PairIo {
  sh: typeof sh;
  runBuild: typeof runBuild;
}

export function realDeps(args: PairArgs, io: PairIo = { sh, runBuild }): PairDeps {
  const harnessConfig = join(HERE, "tauri.behavior.conf.json");
  return {
    revParse: (repo, ref) => io.sh("git", ["rev-parse", "--verify", `${ref}^{commit}`], repo),
    freeBytes: (path) => {
      mkdirSync(path, { recursive: true });
      const s = statfsSync(path);
      return Number(s.bavail) * Number(s.bsize);
    },
    exists: existsSync,
    removeDir: (path) => rmSync(path, { recursive: true, force: true, maxRetries: 10, retryDelay: 300 }),
    git: (gitArgs, cwd) => void io.sh("git", gitArgs, cwd),
    install: (dir) => void io.sh("npm", ["ci"], dir),
    // The config comes from this checkout, not the worktree: a commit that predates the harness can still be built
    // under the harness's own identifier.
    build: (dir, targetDir) => void io.sh("npx", ["tauri", "build", "--no-bundle", "--config", `"${harnessConfig}"`], dir, { CARGO_TARGET_DIR: targetDir }),
    // The shared folder keeps the last build's exe. A build that exits 0 without relinking would leave it, and it would be
    // copied out as this commit's: so it is deleted before each build, and a build that made none is an error.
    clearBuild: (targetDir) => rmSync(join(targetDir, "release", "dream-command.exe"), { force: true }),
    copyBuild: (targetDir, to) => {
      const exe = join(targetDir, "release", "dream-command.exe");
      if (!existsSync(exe)) throw new Error(`the build made no ${exe}`);
      copyFileSync(exe, to);
    },
    run: async (exe, out, sha) => {
      await io.runBuild({ exe, out, identifier: "com.twinrootsllc.dreamcommand.behavior", port: args.port, scenarios: args.scenarios, sha, keepWork: false, runs: 1 });
    }
  };
}

async function main(): Promise<void> {
  const args = parsePairArgs(process.argv.slice(2));
  mkdirSync(args.out, { recursive: true });
  const result = await runPair(
    { repo: args.repo, base: args.base, candidate: args.candidate, workRoot: args.workRoot, out: args.out, targetDir: args.targetDir, minFreeBytes: args.minFreeGb * GB },
    realDeps(args)
  );
  writeFileSync(join(args.out, "pair.json"), `${JSON.stringify(result, null, 2)}\n`);
  const readRun = (dir: string) => JSON.parse(readFileSync(join(dir, "run.json"), "utf8")) as Run;
  const masks = args.masks ? (JSON.parse(readFileSync(args.masks, "utf8")) as Record<string, Rect[]>) : undefined;
  const budget = JSON.parse(readFileSync(join(HERE, "memory-budget.json"), "utf8")) as { mib: Record<string, number> };
  const comparison = compareBuilds({
    base: { run: readRun(result.base.out), dir: result.base.out },
    candidate: { run: readRun(result.candidate.out), dir: result.candidate.out },
    inventory: loadInventory(join(HERE, "inventory.json")),
    masks,
    memoryBudgetMiB: budget.mib,
    diffDir: join(args.out, "diff"),
    maxDiffPixels: args.maxDiffPixels
  });
  writeFileSync(join(args.out, "compare.json"), `${JSON.stringify(comparison, null, 2)}\n`);
  const report = renderReport(comparison);
  writeFileSync(join(args.out, "report.md"), report);
  console.log(report);
  console.log(`disk used by the pair: ${(result.disk.usedBytes / GB).toFixed(1)} GB (${(result.disk.freeBeforeBytes / GB).toFixed(1)} GB free before, ${(result.disk.freeAfterBytes / GB).toFixed(1)} GB after)`);
  process.exitCode = exitCodeFor(comparison);
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  main().catch((error) => {
    console.error(error instanceof Error ? error.message : String(error));
    process.exit(2);
  });
}
