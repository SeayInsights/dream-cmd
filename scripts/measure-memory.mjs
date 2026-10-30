// Measures the memory of one running app and every process it started, against the ADR 0002 budget.
//
//   node scripts/measure-memory.mjs --pid 1234 --label "project open" [--samples 5] [--interval 5] [--budget 600] [--out file.json]
//   node scripts/measure-memory.mjs --exe dream-command.exe ...      (refused if two processes have that name)
//   node scripts/measure-memory.mjs --processes-file table.json ...  (read the process table from a JSON file of
//                                                                    ProcessInfo rows instead of the machine: for tests and replays;
//                                                                    a list of such lists gives one table per sample)
//
// The figure is the private working set summed over the root and everything below it (see src/tools/memoryMeasure.ts).
// Windows only. Exit code: 0 measured and under the budget, 3 measured and over it, 2 could not measure or the
// measurement is not valid (a process of the app outside its tree, or another instance of it running: the report says
// which, and gives no verdict against the budget).
import { readFileSync, writeFileSync } from "node:fs";
import { collectProcesses } from "../src/tools/collectProcesses.ts";
import { checksOf, conclude, formatReport, resolveRoot, selectTree, sharedWebViewInstances, summarize } from "../src/tools/memoryMeasure.ts";

function usage(message) {
  if (message) console.error(message);
  console.error('usage: node scripts/measure-memory.mjs (--pid N | --exe NAME) [--expect-webview true] [--processes-file FILE] [--label TEXT] [--samples N] [--interval SECONDS] [--budget MIB] [--out FILE]');
  process.exit(2);
}

const args = new Map();
const argv = process.argv.slice(2);
for (let i = 0; i < argv.length; i += 2) {
  if (!argv[i].startsWith("--") || argv[i + 1] === undefined) usage(`bad argument: ${argv[i]}`);
  args.set(argv[i].slice(2), argv[i + 1]);
}
const known = new Set(["pid", "exe", "label", "samples", "interval", "budget", "out", "processes-file", "expect-webview"]);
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
// `--expect-webview true`: the program is a WebView2 app, so a sample whose tree has no WebView2 browser and renderer
// (the window had not started, or its WebView2 belongs to another instance) voids the run.
const expectWebView = args.get("expect-webview") === "true";
if (args.has("expect-webview") && args.get("expect-webview") !== "true") usage("--expect-webview takes true");

const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const fileTables = args.has("processes-file") ? JSON.parse(readFileSync(args.get("processes-file"), "utf8")) : null;
const source = fileTables === null ? "machine" : `file ${args.get("processes-file")}`;
const readProcesses = (sample = 0) => (fileTables === null ? collectProcesses() : Array.isArray(fileTables[0]) ? fileTables[Math.min(sample, fileTables.length - 1)] : fileTables);

try {
  const root = resolveRoot(readProcesses(), query);
  const totals = [];
  // what every sample found, not only the last: a claim that nothing was missing or stray needs all of them
  const perSample = [];
  let sharedInstances = [];
  let last;
  for (let i = 0; i < samples; i++) {
    if (i > 0) await sleep(interval * 1000);
    const all = readProcesses(i);
    const { members, strays } = selectTree(all, root.pid);
    last = { members, strays, summary: summarize(members, root.pid), at: new Date().toISOString() };
    totals.push(last.summary.privateWorkingSet);
    perSample.push({ at: last.at, total: last.summary.privateWorkingSet, processes: members.length, ...checksOf(last.summary, strays) });
    // across ALL samples: an instance that was there for one sample and gone for the next still voids the run
    sharedInstances = [...new Set([...sharedInstances, ...sharedWebViewInstances(all, members, root.pid).map((p) => p.pid)])];
    console.error(`sample ${i + 1}/${samples}: ${(last.summary.privateWorkingSet / 1048576).toFixed(1)} MiB across ${members.length} processes`);
  }
  const outcome = conclude({ totals, perSample, sharedInstances, expectWebView, budgetMiB });
  const sampleSummary = outcome.samples;
  const report = formatReport({ label, rootPid: root.pid, summary: last.summary, samples: sampleSummary, strays: last.strays, perSample, budgetMiB, invalidReasons: outcome.reasons, source });
  console.log(report);
  if (args.has("out")) {
    writeFileSync(
      args.get("out"),
      JSON.stringify({ label, source, rootPid: root.pid, rootName: root.name, budgetMiB, valid: outcome.valid, invalidReasons: outcome.reasons, totals, perSample, sampleSummary, lastSample: { at: last.at, summary: last.summary, members: last.members, strays: last.strays } }, null, 2)
    );
  }
  process.exit(outcome.exitCode);
} catch (error) {
  console.error(error instanceof Error ? error.message : String(error));
  process.exit(2);
}
