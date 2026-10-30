// Measures the memory of one running app and every process it started, against the ADR 0002 budget.
//
//   node scripts/measure-memory.mjs --pid 1234 --label "project open" [--samples 5] [--interval 5] [--budget 600] [--out file.json]
//   node scripts/measure-memory.mjs --exe dream-command.exe ...      (refused if two processes have that name)
//
// The figure is the private working set summed over the root and everything below it (see src/tools/memoryMeasure.ts).
// Windows only. Exit code: 0 measured and under the budget, 3 measured and over it, 2 could not measure.
import { writeFileSync } from "node:fs";
import { collectProcesses } from "../src/tools/collectProcesses.ts";
import { exitCodeFor, formatReport, resolveRoot, selectTree, summarize, summarizeSamples } from "../src/tools/memoryMeasure.ts";

function usage(message) {
  if (message) console.error(message);
  console.error('usage: node scripts/measure-memory.mjs (--pid N | --exe NAME) [--label TEXT] [--samples N] [--interval SECONDS] [--budget MIB] [--out FILE]');
  process.exit(2);
}

const args = new Map();
const argv = process.argv.slice(2);
for (let i = 0; i < argv.length; i += 2) {
  if (!argv[i].startsWith("--") || argv[i + 1] === undefined) usage(`bad argument: ${argv[i]}`);
  args.set(argv[i].slice(2), argv[i + 1]);
}
const known = new Set(["pid", "exe", "label", "samples", "interval", "budget", "out"]);
for (const key of args.keys()) if (!known.has(key)) usage(`unknown option --${key}`);
const positive = (name, fallback) => {
  if (!args.has(name)) return fallback;
  const n = Number(args.get(name));
  if (!Number.isFinite(n) || n <= 0) usage(`--${name} must be a positive number`);
  return n;
};
if (args.has("pid") === args.has("exe")) usage("give exactly one of --pid and --exe");
const query = args.has("pid") ? { pid: positive("pid") } : { exeName: args.get("exe") };
const samples = Math.floor(positive("samples", 5));
const interval = positive("interval", 5);
const budgetMiB = positive("budget", 600);
const label = args.get("label") ?? "unlabelled";

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

try {
  const root = resolveRoot(collectProcesses(), query);
  const totals = [];
  // what every sample found, not only the last: a claim that nothing was missing or stray needs all of them
  const perSample = [];
  let last;
  for (let i = 0; i < samples; i++) {
    if (i > 0) await sleep(interval * 1000);
    const { members, strays } = selectTree(collectProcesses(), root.pid);
    last = { members, strays, summary: summarize(members, root.pid), at: new Date().toISOString() };
    totals.push(last.summary.privateWorkingSet);
    perSample.push({ at: last.at, total: last.summary.privateWorkingSet, processes: members.length, incomplete: last.summary.incomplete, strays: strays.map((p) => p.pid) });
    console.error(`sample ${i + 1}/${samples}: ${(last.summary.privateWorkingSet / 1048576).toFixed(1)} MiB across ${members.length} processes`);
  }
  const sampleSummary = summarizeSamples(totals);
  const report = formatReport({ label, rootPid: root.pid, summary: last.summary, samples: sampleSummary, strays: last.strays, perSample, budgetMiB });
  console.log(report);
  if (args.has("out")) {
    writeFileSync(
      args.get("out"),
      JSON.stringify({ label, rootPid: root.pid, rootName: root.name, budgetMiB, totals, perSample, sampleSummary, lastSample: { at: last.at, summary: last.summary, members: last.members, strays: last.strays } }, null, 2)
    );
  }
  process.exit(exitCodeFor(sampleSummary, budgetMiB));
} catch (error) {
  console.error(error instanceof Error ? error.message : String(error));
  process.exit(2);
}
