// Replays the known defects (behavior/lib/defects.ts) against a clean commit and says whether the comparison sees each.
//
//   node behavior/replay.ts --ref <commit> --out <folder> [--control <compare.json of the clean build against itself>]
//        [--only <defect id>] [--work-root <folder>] [--target-dir <folder>] [--min-free-gb 20]
//
// For each defect: the clean commit and the same commit with the defect put back are built, run and compared exactly as
// behavior/pair.ts does. Writes <out>/<id>/compare.json and report.md, and <out>/replay.json. Exit 0 when every defect
// was caught, 1 when one was not, 2 when a replay could not be made. Windows only.
import { readFileSync, writeFileSync, mkdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { compareBuilds, renderReport } from "./lib/compare.ts";
import { DEFECTS, applyDefect, judgeReplay, type Defect } from "./lib/defects.ts";
import type { Run } from "./lib/evidence.ts";
import { runPair } from "./lib/pair.ts";
import { loadInventory } from "./inventory.ts";
import { parsePairArgs, realDeps } from "./pair.ts";

const HERE = dirname(fileURLToPath(import.meta.url));
const GB = 1024 ** 3;

/** Puts a defect into the candidate's worktree only: the base must stay clean or there is nothing to compare it with. */
export function prepareFor(defect: Defect, io: { read(path: string): string; write(path: string, text: string): void }): (side: "base" | "candidate", dir: string) => void {
  return (side, dir) => {
    if (side !== "candidate") return;
    const path = join(dir, defect.file);
    io.write(path, applyDefect(io.read(path), defect));
  };
}

interface ReplayResult {
  id: string;
  history: string;
  expectedScenario: string;
  caught: boolean;
  verdicts: Record<string, string>;
  otherScenariosThatDiffer: string[];
  differences: string[];
}

/** 0 when every defect was caught, 1 when one was not. */
export function replayExitCode(results: Array<{ caught: boolean }>): 0 | 1 {
  return results.every((r) => r.caught) ? 0 : 1;
}

async function main(): Promise<void> {
  const argv = process.argv.slice(2);
  const take = (name: string): string | undefined => {
    const i = argv.indexOf(`--${name}`);
    if (i < 0) return undefined;
    const value = argv[i + 1];
    argv.splice(i, 2);
    return value;
  };
  const ref = take("ref");
  const control = take("control");
  const only = take("only");
  if (!ref) throw new Error("--ref is required (the clean commit)");
  const args = parsePairArgs(["--base", ref, "--candidate", ref, ...argv]);
    // read first: a control file that cannot be read would otherwise be found only after every build
  const controlCounts = control ? (JSON.parse(readFileSync(control, "utf8")) as { counts: Record<string, number> }).counts : null;
  const chosen = DEFECTS.filter((d) => only === undefined || d.id === only);
  if (chosen.length === 0) throw new Error(`no defect "${only}"; the defects are ${DEFECTS.map((d) => d.id).join(", ")}`);

  const inventory = loadInventory(join(HERE, "inventory.json"));
  const budget = (JSON.parse(readFileSync(join(HERE, "memory-budget.json"), "utf8")) as { mib: Record<string, number> }).mib;
  const readRun = (dir: string) => JSON.parse(readFileSync(join(dir, "run.json"), "utf8")) as Run;
  const results: ReplayResult[] = [];
  let sha = "";

  for (const defect of chosen) {
    const out = join(args.out, defect.id);
    mkdirSync(out, { recursive: true });
    const deps = realDeps(args);
    const pair = await runPair(
      {
        repo: args.repo,
        base: ref,
        candidate: ref,
        workRoot: join(args.workRoot, defect.id),
        out,
        targetDir: args.targetDir,
        minFreeBytes: args.minFreeGb * GB
      },
      {
        ...deps,
        prepare: prepareFor(defect, { read: (path) => readFileSync(path, "utf8"), write: (path, text) => writeFileSync(path, text) })
      }
    );
    sha = pair.base.sha;
    const comparison = compareBuilds({
      base: { run: readRun(pair.base.out), dir: pair.base.out },
      candidate: { run: readRun(pair.candidate.out), dir: pair.candidate.out },
      inventory,
      memoryBudgetMiB: budget,
      diffDir: join(out, "diff")
    });
    writeFileSync(join(out, "compare.json"), `${JSON.stringify(comparison, null, 2)}\n`);
    writeFileSync(join(out, "report.md"), renderReport(comparison));
    const verdict = judgeReplay(comparison, defect);
    const differing = comparison.scenarios.flatMap((s) => s.items.filter((i) => i.verdict !== "same").map((i) => `${s.scenario}/${i.name}: ${i.detail}`));
    console.log(`${defect.id}: ${verdict.caught ? "CAUGHT" : "NOT CAUGHT"} (${defect.expect.scenario} was ${verdict.verdict ?? "absent"})`);
    for (const line of differing) console.log(`  ${line}`);
    results.push({
      id: defect.id,
      history: defect.history,
      expectedScenario: defect.expect.scenario,
      caught: verdict.caught,
      verdicts: Object.fromEntries(comparison.scenarios.map((s) => [s.scenario, s.verdict])),
      otherScenariosThatDiffer: verdict.other,
      differences: differing
    });
  }

  writeFileSync(
    join(args.out, "replay.json"),
    `${JSON.stringify({ measured: new Date().toISOString().slice(0, 10), sha, control: controlCounts, results }, null, 2)}\n`
  );
  process.exitCode = replayExitCode(results);
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  main().catch((error) => {
    console.error(error instanceof Error ? error.message : String(error));
    process.exit(2);
  });
}
