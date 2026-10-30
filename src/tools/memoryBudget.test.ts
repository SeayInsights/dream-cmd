import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { compareToBudget, summarizeSamples } from "./memoryMeasure";

// Holds ADR 0002's measured figures to the committed record they come from (docs/measurements/2026-10-30-memory.json,
// written from the raw runs by the work order's evidence), recomputing every number from the raw samples. It cannot say
// the measurement was done honestly; it says the ADR and the record agree, that each claim in the ADR follows from the
// samples, and that what the record says about the method is what the ADR says.
const read = (relative: string) => readFileSync(new URL(relative, import.meta.url), "utf8");
const adr = read("../../docs/adr/0002-tauri-rust-shell.md");

interface Checks {
  incomplete: number[];
  strays: number[];
}
interface State {
  state: string;
  processes: number;
  privateWorkingSetBytes: number[];
  workingSetBytesLastSample: number;
  privateBytesLastSample: number;
  byRoleLastSample: { [role: string]: { count: number; privateWorkingSet: number } };
  perSample?: Array<Checks & { processes: number }>;
  lastSampleChecks?: Checks;
}
interface Run {
  run: string;
  madeBy: string;
  debugPort: boolean;
  perSampleChecks: boolean;
  states: State[];
}
interface MeasurementRecord {
  budgetMiB: number;
  metric: string;
  app: { viteBundleJsBytes: number; executableBytes: number };
  machine: { os: string; ramMiB: number; cpu: string; cpuLoadPercentBeforeTheBuild: number; webview2Runtime: string };
  instances: string;
  method: {
    settleSecondsBeforeEachState: number;
    samplesPerState: number;
    secondsBetweenSamples: number;
    agentsRunning: number;
    debugPortOpenInFullRuns: boolean;
    noDebugPortStartDelaySeconds: number;
    processTableSource: string;
  };
  independentChecks: { outsideTreeSearch: { processesFoundOutsideTheTree: number } };
  notes: { launchedOutlier: { run: string; causeInvestigated: boolean } };
  runs: Run[];
  noDebugPortLaunches: Array<State & { run: string }>;
}
const record = JSON.parse(read("../../docs/measurements/2026-10-30-memory.json")) as MeasurementRecord;
const MIB = 1024 * 1024;
const one = (n: number) => n.toFixed(1);
const median = (s: State) => summarizeSamples(s.privateWorkingSetBytes).median / MIB;
const range = (values: number[]) => ({ lo: Math.min(...values), hi: Math.max(...values) });
const stateNames = record.runs[0].states.map((s) => s.state);
const across = (name: string) => record.runs.map((r) => r.states.find((s) => s.state === name)!);
const allStates = [...record.runs.flatMap((r) => r.states), ...record.noDebugPortLaunches];

describe("the memory measurement record", () => {
  it("has the same states, in the same order, in every run, each with the number of samples the method says", () => {
    expect(record.runs.length).toBeGreaterThanOrEqual(2);
    for (const run of record.runs) {
      expect(run.states.map((s) => s.state)).toEqual(stateNames);
      for (const s of run.states) expect(s.privateWorkingSetBytes.length, `${run.run} ${s.state}`).toBe(record.method.samplesPerState);
    }
    for (const s of record.noDebugPortLaunches) expect(s.privateWorkingSetBytes.length).toBe(record.method.samplesPerState);
  });

  it("counts each state's processes two ways that agree, and the same number of processes in every run", () => {
    for (const s of allStates) {
      const byRole = Object.values(s.byRoleLastSample).reduce((sum, r) => sum + r.count, 0);
      expect(byRole, s.state).toBe(s.processes);
    }
    for (const name of stateNames) expect(new Set(across(name).map((s) => s.processes)).size, name).toBe(1);
  });

  it("keeps every sample's checks for the runs that say they did, and the last sample's for the others", () => {
    for (const run of record.runs) {
      for (const s of run.states) {
        if (run.perSampleChecks) {
          expect(s.perSample, `${run.run} ${s.state}`).toHaveLength(record.method.samplesPerState);
          expect(s.lastSampleChecks).toBeUndefined();
        } else {
          expect(s.lastSampleChecks, `${run.run} ${s.state}`).toBeDefined();
        }
      }
    }
    for (const s of record.noDebugPortLaunches) expect(s.perSample).toHaveLength(record.method.samplesPerState);
  });

  it("measures the budget the ADR's Decision states, by the metric the ADR names", () => {
    expect(record.budgetMiB).toBe(600);
    expect(adr).toMatch(/under about 600 MB across all processes/);
    expect(record.metric).toMatch(/private working set/i);
  });
});

describe("ADR 0002's measurement", () => {
  it("has a row for every measured state with its process count, the lowest and highest median over all runs, and the ranges of the other two measures", () => {
    for (const name of stateNames) {
      const runs = across(name);
      const medians = range(runs.map(median));
      const ws = range(runs.map((s) => s.workingSetBytesLastSample / MIB));
      const pb = range(runs.map((s) => s.privateBytesLastSample / MIB));
      const row = `| ${name} | ${runs[0].processes} | ${one(medians.lo)} | ${one(medians.hi)} | ${one(ws.lo)} to ${one(ws.hi)} | ${one(pb.lo)} to ${one(pb.hi)} |`;
      expect(adr, `row for ${name}`).toContain(row);
    }
  });

  it("says how many full runs there were, and the method numbers the record gives: settle time, samples and spacing", () => {
    const m = record.method;
    expect(adr).toContain(`${record.runs.length} full runs`);
    expect(adr).toContain(`left alone for ${m.settleSecondsBeforeEachState} seconds`);
    expect(adr).toContain(`sampled ${m.samplesPerState} times, ${m.secondsBetweenSamples} seconds apart`);
  });

  it("gives the largest difference between runs in one state, as the record gives it, not a figure from two of them", () => {
    const spread = Math.max(...stateNames.map((name) => {
      const r = range(across(name).map(median));
      return r.hi - r.lo;
    }));
    expect(adr).toContain(`differ by at most ${one(spread)} MiB`);
  });

  it("says under the target in every state of every run if, and only if, every median in the record is under it", () => {
    const all = allStates.map((s) => compareToBudget(summarizeSamples(s.privateWorkingSetBytes).median, record.budgetMiB).within);
    expect(/under the 600 MiB target in every state of every run/.test(adr)).toBe(all.every(Boolean));
    if (!all.every(Boolean)) expect(adr).toMatch(/over the 600 MiB target/);
  });

  it("names the largest median in any run and the margin to the target", () => {
    const largest = Math.max(...record.runs.flatMap((r) => r.states.map(median)));
    expect(adr).toContain(`The largest median in any run is ${one(largest)} MiB, which leaves ${one(record.budgetMiB - largest)} MiB.`);
  });

  it("says that no sample had a stray or a member without a figure only for the runs that checked every sample, and only if that is so", () => {
    const complete = record.runs.filter((r) => r.perSampleChecks);
    const samples = complete.reduce((n, r) => n + r.states.reduce((m, s) => m + (s.perSample?.length ?? 0), 0), 0);
    const clean = [...complete.flatMap((r) => r.states), ...record.noDebugPortLaunches].every((s) => (s.perSample ?? []).every((p) => p.incomplete.length === 0 && p.strays.length === 0));
    const claim = `In the ${complete.length} runs made after the per-sample checks were added (${samples} samples), no sample had a stray process or a member without a figure.`;
    expect(adr.includes(claim)).toBe(clean);
    const partial = record.runs.length - complete.length;
    expect(adr).toContain(`The other ${partial} runs checked only the last sample of each state`);
  });

  it("gives the launches made without the debugging port beside those with it, and says the port was open in the full runs", () => {
    const without = range(record.noDebugPortLaunches.map(median));
    const withPort = range(across("launched").map(median));
    expect(adr).toContain(`Launched without the debugging port, ${record.noDebugPortLaunches.length} launches measured ${one(without.lo)} to ${one(without.hi)} MiB (medians), against ${one(withPort.lo)} to ${one(withPort.hi)} MiB with it`);
    expect(record.method.debugPortOpenInFullRuns).toBe(true);
    expect(adr).toMatch(/remote debugging port/i);
    expect(adr).toMatch(/DevTools/);
  });

  it("says no agents were running, because none exist, in the words the record's method supports", () => {
    expect(record.method.agentsRunning).toBe(0);
    expect(adr).toContain("No agents are running, because none exist yet");
  });

  it("states the bundle size as the record gives it, in exact bytes as well as kB, so a rounded figure cannot stand in for the count", () => {
    const bytes = record.app.viteBundleJsBytes;
    const kb = (bytes / 1000).toLocaleString("en-US", { minimumFractionDigits: 2, maximumFractionDigits: 2 });
    expect(adr).toContain(`${bytes.toLocaleString("en-US")} bytes (${kb} kB)`);
  });

  it("says who made the runs, counted from the record: the runs with the first version of the tool, then the later ones", () => {
    const first = record.runs.filter((r) => !r.perSampleChecks);
    const later = record.runs.filter((r) => r.perSampleChecks);
    const authors = first.filter((r) => r.madeBy === "author").length;
    const reviewers = first.filter((r) => r.madeBy.startsWith("independent reviewer")).length;
    expect(authors + reviewers).toBe(first.length);
    expect(later.every((r) => r.madeBy === "author")).toBe(true);
    expect(adr).toContain(`${record.runs.length} full runs: ${authors} by the author and ${reviewers} by an independent reviewer with the first version of the tool, then ${later.length} by the author after per-sample checks were added`);
  });

  it("says each run's figure is the median of its samples, and the metric in the words Task Manager uses", () => {
    expect(record.method.samplesPerState).toBe(5);
    expect(adr).toContain("the median of the five is that run's figure for the state");
    expect(adr).toContain('"Memory (active private working set)"');
    expect(adr).toContain("does not count a page shared between processes once per process");
  });

  it("says a stray is reported and not counted", () => {
    expect(adr).toContain("a stray is reported and not counted");
  });

  it("names the run with the highest launched median as the reviewer's, as the record's note does, and says its cause was not investigated only if that is so", () => {
    const launched = record.runs.map((r) => ({ run: r, median: median(r.states.find((s) => s.state === "launched")!) }));
    const highest = launched.reduce((a, b) => (b.median > a.median ? b : a));
    expect(highest.run.run).toBe(record.notes.launchedOutlier.run);
    expect(highest.run.madeBy).toMatch(/^independent reviewer/);
    expect(adr).toContain(`${one(highest.median)} MiB in the independent reviewer's; the highest launched median is that run's`);
    expect(adr.includes("and its cause was not investigated")).toBe(!record.notes.launchedOutlier.causeInvestigated);
  });

  it("says the reviewer found nothing outside the tree only if the record's search found nothing", () => {
    const found = record.independentChecks.outsideTreeSearch.processesFoundOutsideTheTree;
    const sentence = "An independent reviewer also searched the machine for processes naming this app outside its tree after a fresh launch and found none.";
    expect(adr.includes(sentence)).toBe(found === 0);
  });

  it("gives the author's own launch range with and without the port, rounded as the figures are", () => {
    const without = Math.min(...record.noDebugPortLaunches.map(median));
    const authorsWith = Math.max(...record.runs.filter((r) => r.madeBy === "author").map((r) => median(r.states.find((s) => s.state === "launched")!)));
    expect(adr).toContain(`about ${Math.round(without)} to ${Math.round(authorsWith)} MiB in the author's runs`);
  });

  it("says the no-port comparison is not controlled, with the delays the record gives", () => {
    const delay = record.method.noDebugPortStartDelaySeconds;
    const settle = record.method.settleSecondsBeforeEachState;
    expect(adr).toContain("This is not a controlled comparison");
    expect(adr).toContain(`about ${delay + settle} seconds after the process started (${delay} seconds fixed, then the ${settle}-second settle)`);
  });

  it("says every run was one instance, by the process counts in the record, and that the tool now refuses two instances", () => {
    const counts = [...new Set(allStates.map((s) => s.processes))].sort((a, b) => a - b);
    expect(adr).toContain(`every state of every run has ${counts.join(" or ")} processes, which is one instance`);
    expect(adr).toContain("NOT A VALID MEASUREMENT");
    expect(adr).toContain("exit code 2");
  });

  it("states the executable size, the WebView2 runtime, the memory and the CPU reading the record gives", () => {
    expect(adr).toContain(`${record.app.executableBytes.toLocaleString("en-US")} bytes`);
    expect(adr).toContain(`WebView2 runtime ${record.machine.webview2Runtime}`);
    expect(adr).toContain(`${Math.round(record.machine.ramMiB / 1024)} GiB RAM`);
    expect(adr).toContain(`CPU load was read once, ${record.machine.cpuLoadPercentBeforeTheBuild}%`);
    expect(adr).toContain(record.machine.os);
  });

  it("states how the runs were kept to one instance in the words of the record, and why two instances cannot be measured", () => {
    for (const phrase of ["each run stopped its app before the next started", "none was running when the sequence began"]) {
      expect(record.instances).toContain(phrase);
      expect(adr).toContain(phrase);
    }
    expect(adr).toContain("Windows gives a second instance of a WebView2 app the first instance's browser process");
    expect(adr).toContain("the tool now refuses");
  });

  it("says where the process table came from, as the record does, and what the tool refuses to give a verdict on", () => {
    expect(record.method.processTableSource).toMatch(/^the machine/);
    expect(adr).toContain("The process table came from the machine in every run");
    // each sentence of what the tool refuses, and what it cannot see, in full: a change to any of them is noticed
    for (const sentence of [
      'the tool now refuses, with exit code 2 and "NOT A VALID MEASUREMENT" and no verdict, if another process of the program is running or any sample had a stray.',
      "With `--expect-webview true`, which the driver now passes, it also refuses a sample whose tree has no WebView2 browser and renderer: the window had not started, or its WebView2 belongs to another instance.",
      "It gives no verdict, and exits 2, when the total leaves out a member with no figure and is under the budget: a lower bound can show over, never under.",
      "It cannot see a renamed copy of the app that shares its data folder when measured from the original (the copy's renderer sits under the original's browser process and names the original as its host, so it shows only as one process more); measured from the copy, `--expect-webview` refuses it.",
      "It cannot see two instances that have both only just started, nor one that starts and exits between two samples.",
      "The process table came from the machine in every run; the tool's `--processes-file` option, which exists for tests, says in its report and its saved file that its table was not the machine's."
    ]) {
      expect(adr, sentence).toContain(sentence);
    }
  });

  it("is true that the driver passes --expect-webview and waits for the window with the tested functions, since the ADR says it does (the driver is not run by tests: this holds its text)", () => {
    const driver = read("../../scripts/measure-workspace-memory.mjs");
    expect(driver).toContain('"--expect-webview", "true"');
    expect(adr).toContain("which the driver now passes");
    expect(driver).toContain("await waitUntil(() => appWebViewIsUp(collectProcesses(), app.pid), { timeoutMs: 90000,");
    expect(adr).toContain("The launch-only mode now waits until the tree has a WebView2 renderer instead of the fixed 10 seconds");
  });

  it("says every recorded state had a WebView2 browser and a renderer in its tree only if the record shows it, for the runs and for the no-port launches", () => {
    const has = (s: State) => (s.byRoleLastSample["webview-browser"]?.count ?? 0) >= 1 && (s.byRoleLastSample["webview-renderer"]?.count ?? 0) >= 1;
    const runsAll = record.runs.every((r) => r.states.every(has));
    const noPortAll = record.noDebugPortLaunches.every(has);
    expect(adr.includes("In the last sample of every state of every recorded run the tree held a WebView2 browser and a renderer (the roles were kept for the last sample only); the recorded runs were not made with `--expect-webview`.")).toBe(runsAll);
    expect(adr.includes("each of the 3 recorded no-port launches had a WebView2 browser and a renderer in its tree in its last sample.")).toBe(noPortAll && record.noDebugPortLaunches.length === 3);
    // what the per-sample data supports beyond the last sample: the same number of processes in every sample
    const perSampleStates = [...record.runs.filter((r) => r.perSampleChecks).flatMap((r) => r.states), ...record.noDebugPortLaunches];
    const steady = perSampleStates.every((s) => (s.perSample ?? []).every((p) => p.processes === s.processes));
    expect(perSampleStates.length).toBe(3 * 5 + 3);
    expect(adr.includes("In the 3 runs with per-sample checks and the 3 no-port launches, every sample had the same number of processes as its state's last sample.")).toBe(steady);
    expect(adr).toContain("The launch-only mode now waits until the tree has a WebView2 renderer instead of the fixed 10 seconds");
  });

  it("states what the measurement does not cover", () => {
    for (const limit of [/one machine/i, /this repository/i, /not a large project/i, /not under use/i]) expect(adr).toMatch(limit);
  });
});
