// Measures the memory of one running app and everything it started, for the ADR 0002 budget. These are the pure
// parts: turning two Windows process listings into rows, choosing the app's tree, adding it up and writing the
// report. Reading the listings is `collectProcesses.ts`; the command line is `scripts/measure-memory.mjs`.
//
// The figure is the PRIVATE WORKING SET: the pages a process holds that no other process shares (what Task
// Manager shows as "Memory (active private working set)"). Adding it across processes does not count a shared
// page twice. The working set and the private bytes are reported beside it, never added in its place.
// Erasable TypeScript only (no enums, no parameter properties): Node runs this file directly.

export interface ProcessInfo {
  pid: number;
  ppid: number;
  name: string;
  commandLine: string;
  /** Bytes, or null when the counters could not be read for this process. Null is not zero. */
  privateWorkingSet: number | null;
  workingSet: number | null;
  privateBytes: number | null;
}

export type Role =
  | "app"
  | "webview-browser"
  | "webview-gpu"
  | "webview-renderer"
  | "webview-utility"
  | "webview-crashpad"
  | "webview-other"
  | "child";

const MIB = 1024 * 1024;
const mib = (bytes: number) => (bytes / MIB).toFixed(1);

function numberOrNull(value: unknown): number | null {
  if (value === null || value === undefined || value === "") return null;
  const n = typeof value === "number" ? value : Number(value);
  return Number.isFinite(n) ? n : null;
}

/**
 * One row per process in the process table, with its counters. A process the counters have no row for keeps its row
 * with no figures (it is still part of the tree). A counter row with no process, or no pid, is dropped.
 */
export function joinProcessData(perf: unknown[], procs: unknown[]): ProcessInfo[] {
  const counters = new Map<number, Record<string, unknown>>();
  for (const row of perf as Array<Record<string, unknown>>) {
    const pid = numberOrNull(row.IDProcess);
    if (pid !== null) counters.set(pid, row);
  }
  const rows: ProcessInfo[] = [];
  for (const row of procs as Array<Record<string, unknown>>) {
    const pid = numberOrNull(row.ProcessId);
    if (pid === null) continue;
    const c = counters.get(pid);
    rows.push({
      pid,
      ppid: numberOrNull(row.ParentProcessId) ?? 0,
      name: typeof row.Name === "string" ? row.Name : "",
      commandLine: typeof row.CommandLine === "string" ? row.CommandLine : "",
      privateWorkingSet: c ? numberOrNull(c.WorkingSetPrivate) : null,
      workingSet: c ? numberOrNull(c.WorkingSet) : null,
      privateBytes: c ? numberOrNull(c.PrivateBytes) : null
    });
  }
  return rows;
}

export interface RootQuery {
  pid?: number;
  exeName?: string;
}

/** The process to measure from. A name that two processes share is refused, not guessed: it would measure the wrong app. */
export function resolveRoot(all: ProcessInfo[], query: RootQuery): ProcessInfo {
  if (query.pid !== undefined) {
    const found = all.find((p) => p.pid === query.pid);
    if (!found) throw new Error(`no process with pid ${query.pid} is running`);
    return found;
  }
  if (query.exeName !== undefined) {
    const wanted = query.exeName.toLowerCase();
    const matches = all.filter((p) => p.name.toLowerCase() === wanted);
    if (matches.length === 0) throw new Error(`no process named ${query.exeName} is running`);
    if (matches.length > 1) {
      throw new Error(`${matches.length} processes are named ${query.exeName} (pids ${matches.map((p) => p.pid).join(", ")}): pass the pid of the one to measure`);
    }
    return matches[0];
  }
  throw new Error("give a pid or a program name to measure");
}

const hostFlag = (root: ProcessInfo) => `--webview-exe-name=${root.name}`.toLowerCase();

/** The WebView2 data folder a command line names, normalised so two spellings of one folder compare equal; null if none. */
function userDataDir(commandLine: string): string | null {
  const found = /--user-data-dir=(?:"([^"]*)"|(\S+))/i.exec(commandLine);
  const raw = found ? (found[1] ?? found[2]) : null;
  if (raw === null || raw === undefined || raw === "") return null;
  return raw.replace(/\\/g, "/").replace(/\/+$/, "").toLowerCase();
}

/**
 * The root and every process below it, by parent links, plus the strays: WebView2 processes that belong to the root's
 * app but are not below it. A process belongs to the app when it names the root's program as its host
 * (`--webview-exe-name`) or uses the same WebView2 data folder as a member (`--user-data-dir`): the crash handler
 * carries only the second. A stray is not counted; it is reported, because "all the app's processes" is a claim and
 * an orphan, or another instance of the same app, would make it false without anyone seeing.
 */
export function selectTree(all: ProcessInfo[], rootPid: number): { members: ProcessInfo[]; strays: ProcessInfo[] } {
  const root = all.find((p) => p.pid === rootPid);
  if (!root) throw new Error(`no process with pid ${rootPid} is running`);
  const children = new Map<number, ProcessInfo[]>();
  for (const p of all) {
    if (p.pid === p.ppid) continue;
    const list = children.get(p.ppid) ?? [];
    list.push(p);
    children.set(p.ppid, list);
  }
  const members: ProcessInfo[] = [];
  const seen = new Set<number>();
  const queue = [root];
  while (queue.length > 0) {
    const next = queue.shift()!;
    if (seen.has(next.pid)) continue;
    seen.add(next.pid);
    members.push(next);
    for (const child of children.get(next.pid) ?? []) queue.push(child);
  }
  const flag = hostFlag(root);
  const dataDirs = new Set<string>();
  for (const m of members) {
    if (m.name.toLowerCase() !== "msedgewebview2.exe") continue;
    const dir = userDataDir(m.commandLine);
    if (dir !== null) dataDirs.add(dir);
  }
  const strays = all.filter((p) => {
    if (seen.has(p.pid) || p.name.toLowerCase() !== "msedgewebview2.exe") return false;
    const dir = userDataDir(p.commandLine);
    return p.commandLine.toLowerCase().includes(flag) || (dir !== null && dataDirs.has(dir));
  });
  return { members, strays };
}

/**
 * Other running processes of the root's program, when that program is a WebView2 app. Windows gives a second instance
 * of a WebView2 app the first instance's browser process, so the second one's renderer is a child of the FIRST one's
 * tree and its own tree is nearly empty: neither can be measured apart from the other. A program counts as a WebView2
 * app if any WebView2 process on the machine names it as its host. Other programs that merely share the name (two
 * `node.exe`) are not named.
 */
export function sharedWebViewInstances(all: ProcessInfo[], members: ProcessInfo[], rootPid: number): ProcessInfo[] {
  const root = members.find((p) => p.pid === rootPid);
  if (!root) throw new Error(`pid ${rootPid} is not among the members`);
  const flag = hostFlag(root);
  const isWebViewApp = all.some((p) => p.name.toLowerCase() === "msedgewebview2.exe" && p.commandLine.toLowerCase().includes(flag));
  if (!isWebViewApp) return [];
  const inTree = new Set(members.map((p) => p.pid));
  return all.filter((p) => p.pid !== rootPid && !inTree.has(p.pid) && p.name.toLowerCase() === root.name.toLowerCase());
}

/**
 * Members of the tree that are WebView2 processes of ANOTHER program: they name a different host in
 * `--webview-exe-name`. A renamed copy of the app that shares this app's WebView2 data folder gets this app's browser
 * process, so its renderer lands in this tree while naming the copy as its host. The crash handler names no host and
 * is not named here.
 */
export function foreignHostPids(members: ProcessInfo[], root: ProcessInfo): number[] {
  const own = root.name.toLowerCase();
  const foreign: number[] = [];
  for (const p of members) {
    if (p.name.toLowerCase() !== "msedgewebview2.exe") continue;
    const host = /--webview-exe-name=(?:"([^"]*)"|(\S+))/i.exec(p.commandLine);
    const named = host ? (host[1] ?? host[2]) : null;
    if (named !== null && named !== undefined && named.toLowerCase() !== own) foreign.push(p.pid);
  }
  return foreign;
}

export function roleOf(p: ProcessInfo, root: ProcessInfo): Role {
  if (p.pid === root.pid) return "app";
  if (p.name.toLowerCase() !== "msedgewebview2.exe") return "child";
  const type = /--type=([\w-]+)/.exec(p.commandLine)?.[1];
  if (type === undefined) return "webview-browser";
  if (type === "gpu-process") return "webview-gpu";
  if (type === "renderer") return "webview-renderer";
  if (type === "utility") return "webview-utility";
  if (type === "crashpad-handler") return "webview-crashpad";
  return "webview-other";
}

export interface Summary {
  count: number;
  privateWorkingSet: number;
  workingSet: number;
  privateBytes: number;
  byRole: Record<string, { count: number; privateWorkingSet: number }>;
  /** Pids of members with no private working set figure. The totals then leave them out: they are a lower bound. */
  incomplete: number[];
}

export function summarize(members: ProcessInfo[], rootPid: number): Summary {
  const root = members.find((p) => p.pid === rootPid);
  if (!root) throw new Error(`pid ${rootPid} is not among the members`);
  const summary: Summary = { count: members.length, privateWorkingSet: 0, workingSet: 0, privateBytes: 0, byRole: {}, incomplete: [] };
  for (const p of members) {
    const role = roleOf(p, root);
    const entry = (summary.byRole[role] ??= { count: 0, privateWorkingSet: 0 });
    entry.count += 1;
    if (p.privateWorkingSet === null) summary.incomplete.push(p.pid);
    else {
      summary.privateWorkingSet += p.privateWorkingSet;
      entry.privateWorkingSet += p.privateWorkingSet;
    }
    summary.workingSet += p.workingSet ?? 0;
    summary.privateBytes += p.privateBytes ?? 0;
  }
  return summary;
}

export interface SampleSummary {
  samples: number;
  min: number;
  median: number;
  max: number;
}

export function summarizeSamples(totals: number[]): SampleSummary {
  if (totals.length === 0) throw new Error("no samples: that is not zero bytes");
  const sorted = [...totals].sort((a, b) => a - b);
  const mid = Math.floor(sorted.length / 2);
  const median = sorted.length % 2 === 1 ? sorted[mid] : (sorted[mid - 1] + sorted[mid]) / 2;
  return { samples: sorted.length, min: sorted[0], median, max: sorted[sorted.length - 1] };
}

export function compareToBudget(bytes: number, budgetMiB: number) {
  const totalMiB = bytes / MIB;
  return { budgetMiB, totalMiB, within: totalMiB < budgetMiB, marginMiB: budgetMiB - totalMiB };
}

/** What one sample found, by pid: the members it had no figure for, and the strays it saw. */
export function checksOf(summary: Summary, strays: ProcessInfo[]): SampleChecks {
  return { incomplete: summary.incomplete, strays: strays.map((p) => p.pid) };
}

export interface Conclusion {
  samples: SampleSummary;
  /** False when something that belongs to the app was outside the tree (a stray), or another instance is running: then no figure means anything. */
  valid: boolean;
  /** 0 under the budget, 3 over it, 2 not a valid measurement. */
  exitCode: 0 | 2 | 3;
  reasons: string[];
  /** Some sample had a member with no figure: the totals leave it out. */
  lowerBound: boolean;
}

/** The outcome of a whole measurement, from every sample's total and checks. A stray or another instance voids it. */
export function conclude(input: {
  totals: number[];
  perSample: SampleChecks[];
  sharedInstances: number[];
  /** WebView2 processes of another program found in the tree (see `foreignHostPids`), over all samples. */
  foreignHostPids?: number[];
  budgetMiB: number;
}): Conclusion {
  const samples = summarizeSamples(input.totals);
  const reasons: string[] = [];
  const strayPids = [...new Set(input.perSample.flatMap((c) => c.strays))].sort((a, b) => a - b);
  if (strayPids.length > 0) reasons.push(`WebView2 processes of this app were outside its tree (stray pid ${strayPids.join(", ")}), so the total leaves them out`);
  if (input.sharedInstances.length > 0) {
    reasons.push(`another instance of the program is running (pid ${input.sharedInstances.join(", ")}): WebView2 shares one browser process between instances, so neither can be measured apart from the other`);
  }
  const foreign = input.foreignHostPids ?? [];
  if (foreign.length > 0) {
    reasons.push(`WebView2 processes of another program are in the tree (pid ${foreign.join(", ")}): a renamed copy of the app sharing its WebView2 data folder was running, and its memory cannot be told apart from the app's`);
  }
  // A member with no figure is left out of the total, which is then only a lower bound. That can still prove "over" (the
  // true total is at least this), but it can never prove "under".
  const lowerBound = input.perSample.some((c) => c.incomplete.length > 0);
  if (lowerBound && exitCodeFor(samples, input.budgetMiB) === 0) {
    const numbers = input.perSample.map((c, i) => ({ n: i + 1, c })).filter((x) => x.c.incomplete.length > 0);
    const pids = [...new Set(numbers.flatMap((x) => x.c.incomplete))].sort((a, b) => a - b);
    reasons.push(`no figure for pid ${pids.join(", ")} in ${numbers.length === 1 ? "sample" : "samples"} ${listOf(numbers.map((x) => x.n))} of ${input.perSample.length}: the total leaves it out, so it is only a lower bound and cannot show the app is under the budget`);
  }
  const valid = reasons.length === 0;
  return {
    samples,
    valid,
    exitCode: valid ? exitCodeFor(samples, input.budgetMiB) : 2,
    reasons,
    lowerBound
  };
}

/** The exit code of the command line: 0 when the median is under the budget, 3 when it is not (equal is not under). */
export function exitCodeFor(samples: SampleSummary, budgetMiB: number): 0 | 3 {
  return compareToBudget(samples.median, budgetMiB).within ? 0 : 3;
}

/** What one sample found: the members it had no figure for, and the strays it saw. */
export interface SampleChecks {
  incomplete: number[];
  strays: number[];
}

export interface ReportInput {
  label: string;
  rootPid: number;
  summary: Summary;
  samples: SampleSummary;
  /** The strays of the last sample. */
  strays: ProcessInfo[];
  /** The checks of EVERY sample, in order. A claim that none were missing or stray needs all of them. */
  perSample: SampleChecks[];
  budgetMiB: number;
  /** Why the measurement is not valid, if it is not. Then the report gives no verdict against the budget. */
  invalidReasons?: string[];
  /** Where the process table came from: "machine" (the default), or a description of the file it was read from. */
  source?: string;
}

const listOf = (numbers: number[]) =>
  numbers.length <= 1 ? numbers.join("") : `${numbers.slice(0, -1).join(", ")} and ${numbers[numbers.length - 1]}`;

export function formatReport(input: ReportInput): string {
  const { label, rootPid, summary, samples, strays, perSample, budgetMiB } = input;
  const invalid = input.invalidReasons ?? [];
  const verdict = compareToBudget(samples.median, budgetMiB);
  const lines: string[] = [];
  lines.push(`Memory: ${label}`);
  lines.push(`Root pid ${rootPid}, ${summary.count} processes, ${samples.samples} sample${samples.samples === 1 ? "" : "s"}.`);
  lines.push(input.source === undefined || input.source === "machine" ? "Process table: read from the machine." : `Process table: read from ${input.source}, NOT from the machine.`);
  lines.push(`Private working set across the tree (median): ${mib(samples.median)} MiB (lowest ${mib(samples.min)}, highest ${mib(samples.max)}).`);
  if (invalid.length > 0) {
    lines.push("NOT A VALID MEASUREMENT, so there is no verdict against the budget:");
    for (const reason of invalid) lines.push(`  - ${reason}`);
  } else {
    lines.push(
      verdict.within
        ? `That is under the ${budgetMiB} MiB target by ${verdict.marginMiB.toFixed(1)} MiB.`
        : `That is OVER the ${budgetMiB} MiB target by ${(-verdict.marginMiB).toFixed(1)} MiB.`
    );
  }
  lines.push(`(MiB is 1,048,576 bytes, the unit Task Manager calls MB. Beside it, for the last sample: working set ${mib(summary.workingSet)} MiB, private bytes ${mib(summary.privateBytes)} MiB; they are not summed into the figure above.)`);
  lines.push("");
  lines.push("role                 processes   private working set");
  for (const [role, entry] of Object.entries(summary.byRole).sort((a, b) => b[1].privateWorkingSet - a[1].privateWorkingSet)) {
    lines.push(`${role.padEnd(20)} ${String(entry.count).padStart(5)}   ${mib(entry.privateWorkingSet).padStart(12)} MiB`);
  }
  const flagged = perSample.map((c, i) => ({ n: i + 1, ...c })).filter((c) => c.incomplete.length > 0 || c.strays.length > 0);
  lines.push("");
  if (flagged.length === 0) {
    lines.push(`All ${perSample.length} samples checked: no stray process and no member without a figure.`);
  } else {
    lines.push(`WARNING: ${flagged.length === 1 ? "sample" : "samples"} ${listOf(flagged.map((c) => c.n))} of ${perSample.length} had a stray process or a member without a figure:`);
    for (const c of flagged) {
      const parts = [];
      if (c.incomplete.length > 0) parts.push(`no figure for pid ${c.incomplete.join(", ")}`);
      if (c.strays.length > 0) parts.push(`stray pid ${c.strays.join(", ")}`);
      lines.push(`  sample ${c.n}: ${parts.join("; ")}`);
    }
  }
  if (summary.incomplete.length > 0) {
    lines.push("");
    lines.push(`WARNING: no figure for pid ${summary.incomplete.join(", ")}: the total is a lower bound, not a total.`);
  }
  if (strays.length > 0) {
    lines.push("");
    lines.push(`WARNING: ${strays.length} stray WebView2 process${strays.length === 1 ? "" : "es"} belong to this app (they name its host program or its WebView2 data folder) but are not under pid ${rootPid} (pid ${strays.map((p) => p.pid).join(", ")}). They are not counted.`);
  }
  return lines.join("\n");
}
