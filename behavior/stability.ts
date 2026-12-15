// Runs one build several times and says whether the harness gave the same answer each time.
//
//   node behavior/stability.ts --exe <build> --out <folder> --runs 20 [--scenarios ...] [--sha <commit>]
//
// Writes <out>/run-01 ... and <out>/stability.json. Exit 0 only if no piece of evidence or check differed between runs,
// no check failed in every run, and every run's stable digest was the same. Memory is summarised, not compared.
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import type { Run } from "./lib/evidence.ts";
import { compareRuns } from "./lib/stability.ts";
import { parseArgs, runBuild } from "./run.ts";

function median(values: number[]): number {
  const sorted = [...values].sort((a, b) => a - b);
  const mid = Math.floor(sorted.length / 2);
  return sorted.length % 2 === 1 ? sorted[mid]! : (sorted[mid - 1]! + sorted[mid]!) / 2;
}

/** The spread of the app's private working set at each point it was measured, across the runs. */
function memorySpread(dirs: string[], runs: Run[]): Array<{ at: string; runs: number; minMiB: number; medianMiB: number; maxMiB: number }> {
  const keys = new Set(runs.flatMap((r) => r.entries.filter((e) => e.kind === "memory").map((e) => `${e.scenario}/${e.name}`)));
  const MIB = 1024 * 1024;
  return [...keys].sort().map((key) => {
    const values: number[] = [];
    dirs.forEach((dir, i) => {
      const entry = runs[i]!.entries.find((e) => `${e.scenario}/${e.name}` === key);
      if (entry) values.push((JSON.parse(readFileSync(join(dir, entry.file), "utf8")) as { privateWorkingSet: number }).privateWorkingSet / MIB);
    });
    const round = (n: number) => Math.round(n * 10) / 10;
    return { at: key, runs: values.length, minMiB: round(Math.min(...values)), medianMiB: round(median(values)), maxMiB: round(Math.max(...values)) };
  });
}

async function main(): Promise<void> {
  const options = parseArgs(process.argv.slice(2));
  const out = resolve(options.out);
  mkdirSync(out, { recursive: true });
  const runs: Run[] = [];
  const dirs: string[] = [];
  let leftover = 0;
  for (let i = 1; i <= options.runs; i++) {
    const dir = join(out, `run-${String(i).padStart(2, "0")}`);
    const result = await runBuild({ ...options, out: dir, runs: 1 });
    runs.push(result.run);
    dirs.push(dir);
    leftover += result.leftover.length;
    console.log(`run ${i}/${options.runs}: ${result.run.entries.length} pieces of evidence, ${result.failed.length} checks failed, ${result.leftover.length} processes left`);
  }
  const stability = compareRuns(runs);
  const report = {
    ...stability,
    flakeRate: stability.items === 0 ? 0 : stability.unstable.length / stability.items,
    build: runs[0]!.build,
    scenarios: runs[0]!.scenarios,
    processesLeftBehind: leftover,
    memory: memorySpread(dirs, runs)
  };
  writeFileSync(join(out, "stability.json"), `${JSON.stringify(report, null, 2)}\n`);
  console.log(`${stability.runs} runs, ${stability.items} items compared, ${stability.unstable.length} unstable, ${stability.failing.length} failing, digests ${stability.digestsAgree ? "agree" : "DIFFER"}`);
  for (const u of stability.unstable) console.log(`  unstable: ${u.scenario}/${u.name} (${u.kind}): ${u.detail}`);
  for (const f of stability.failing) console.log(`  failing in every run: ${f}`);
  process.exitCode = stability.unstable.length === 0 && stability.failing.length === 0 && stability.digestsAgree && leftover === 0 ? 0 : 1;
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  main().catch((error) => {
    console.error(error instanceof Error ? error.message : String(error));
    process.exit(2);
  });
}
