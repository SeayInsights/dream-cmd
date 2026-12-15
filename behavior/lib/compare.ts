// Two runs, one verdict per scenario and per feature, and a report in plain words.
//
// The words are generated from the verdicts by fixed templates: no model writes a sentence here, so the same comparison
// always reads the same, and every sentence about evidence ends with the file it came from.
//
// What counts as a difference: screenshots by pixel (with masks for regions that legitimately move, and a stated number
// of pixels allowed), text, outlines, calls and console exactly, checks by whether they pass, memory against a recorded
// budget rather than against the other build (memory is a measurement with a spread, not something two runs reproduce).
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import pixelmatch from "pixelmatch";
import { PNG } from "pngjs";
import type { Feature, Inventory } from "../inventory.ts";
import type { EvidenceEntry, Run } from "./evidence.ts";

export type Verdict = "same" | "changed" | "new" | "missing" | "uncovered";
export type ItemVerdict = "same" | "changed" | "new" | "missing";

export interface Rect {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface Item {
  name: string;
  kind: EvidenceEntry["kind"] | "check";
  verdict: ItemVerdict;
  detail: string;
  /** False for a reading that was compared with nothing (memory with no recorded budget): it is not a pass. */
  judged?: boolean;
  /** Paths under each run's folder, and under the diff folder, with forward slashes. */
  files: { base?: string; candidate?: string; diff?: string };
}

export interface ScenarioVerdict {
  scenario: string;
  verdict: Exclude<Verdict, "uncovered">;
  items: Item[];
}

export interface FeatureVerdict {
  id: string;
  area: string;
  risk: Feature["risk"];
  scenario: string | null;
  verdict: Verdict;
  /** Readings of its scenario that were compared with nothing, so "as before" does not cover them. */
  unjudged: number;
}

export interface Comparison {
  base: string | null;
  candidate: string | null;
  features: FeatureVerdict[];
  scenarios: ScenarioVerdict[];
  counts: Record<Verdict, number>;
  /** Checks that fail in both builds: not a change between them, and not a pass either. `<scenario>: <name>`. */
  failingInBoth: string[];
}

export interface CompareInput {
  base: { run: Run; dir: string };
  candidate: { run: Run; dir: string };
  inventory: Inventory;
  /** Regions to ignore, by `<scenario>/<name>` of the screenshot. */
  masks?: Record<string, Rect[]>;
  /** The most private working set, in MiB, the candidate may have at each `<scenario>/<name>` of a memory reading. */
  memoryBudgetMiB?: Record<string, number>;
  /** Where diff images are written. Without it none is. */
  diffDir?: string;
  /** Screenshot pixels allowed to differ. Default 0. */
  maxDiffPixels?: number;
}

const EXAMPLES = 3;
const FAILS_IN_BOTH = "fails in both builds";
const MIB = 1024 * 1024;
const byName = (a: string, b: string) => (a < b ? -1 : a > b ? 1 : 0);
const plural = (n: number, one: string, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;
const clip = (text: string) => (text.length > 80 ? `${text.slice(0, 77)}...` : text);

function lineDifference(before: string, after: string): string {
  const count = (text: string) => {
    const counts = new Map<string, number>();
    for (const line of text.split(/\r?\n/)) counts.set(line, (counts.get(line) ?? 0) + 1);
    return counts;
  };
  const a = count(before);
  const b = count(after);
  const surplus = (from: Map<string, number>, other: Map<string, number>) => {
    const out: string[] = [];
    for (const [line, n] of from) for (let i = 0; i < n - (other.get(line) ?? 0); i++) out.push(line);
    return out;
  };
  const gone = surplus(a, b);
  const added = surplus(b, a);
  if (gone.length === 0 && added.length === 0) return "the same lines, in a different order or with different line endings";
  const quote = (lines: string[]) => lines.slice(0, EXAMPLES).map((l) => `"${clip(l.trim())}"`).join(", ") + (lines.length > EXAMPLES ? ", ..." : "");
  const parts: string[] = [];
  if (gone.length > 0) parts.push(`${plural(gone.length, "line")} gone (${quote(gone)})`);
  if (added.length > 0) parts.push(`${plural(added.length, "line")} added (${quote(added)})`);
  return parts.join("; ");
}

function masked(image: PNG, rects: Rect[]): Uint8Array {
  const data = new Uint8Array(image.data);
  for (const r of rects) {
    for (let y = Math.max(0, r.y); y < Math.min(image.height, r.y + r.height); y++) {
      for (let x = Math.max(0, r.x); x < Math.min(image.width, r.x + r.width); x++) {
        const i = (y * image.width + x) * 4;
        data[i] = 0;
        data[i + 1] = 0;
        data[i + 2] = 0;
        data[i + 3] = 255;
      }
    }
  }
  return data;
}

function compareScreenshots(
  entry: { scenario: string; name: string; file: string },
  baseBytes: Buffer,
  candidateBytes: Buffer,
  input: CompareInput
): { verdict: ItemVerdict; detail: string; diff?: string } {
  let a: PNG;
  let b: PNG;
  try {
    a = PNG.sync.read(baseBytes);
    b = PNG.sync.read(candidateBytes);
  } catch (error) {
    return { verdict: "changed", detail: `a screenshot could not be read, so the two cannot be compared (${error instanceof Error ? error.message : String(error)})` };
  }
  if (a.width !== b.width || a.height !== b.height) {
    return { verdict: "changed", detail: `the screenshot is a different size: ${a.width}x${a.height} before, ${b.width}x${b.height} now` };
  }
  const rects = input.masks?.[`${entry.scenario}/${entry.name}`] ?? [];
  const diff = new PNG({ width: a.width, height: a.height });
  const count = pixelmatch(masked(a, rects), masked(b, rects), diff.data, a.width, a.height, { threshold: 0, includeAA: true });
  const allowed = input.maxDiffPixels ?? 0;
  let diffFile: string | undefined;
  if (count > 0 && input.diffDir !== undefined) {
    diffFile = `${entry.scenario}/${entry.name}.diff.png`;
    const path = join(input.diffDir, diffFile);
    mkdirSync(dirname(path), { recursive: true });
    writeFileSync(path, PNG.sync.write(diff));
  }
  if (count > allowed) {
    const where = rects.length > 0 ? " outside the masked regions" : "";
    return { verdict: "changed", detail: `${plural(count, "pixel")} differ${count === 1 ? "s" : ""}${where} (${a.width}x${a.height})${allowed > 0 ? `, ${allowed} allowed` : ""}`, diff: diffFile };
  }
  const why = count === 0 ? "the bytes differ but every pixel outside the masked regions is the same" : `${plural(count, "pixel")} differ, within the ${allowed} allowed`;
  return { verdict: "same", detail: why, diff: diffFile };
}

/** The private working set in MiB, or null when the reading has no usable number (a failed measurement is not zero). */
function privateMiB(path: string): number | null {
  try {
    const value = (JSON.parse(readFileSync(path, "utf8")) as { privateWorkingSet?: unknown }).privateWorkingSet;
    return typeof value === "number" && Number.isFinite(value) ? value / MIB : null;
  } catch {
    return null;
  }
}

function compareEntry(base: EvidenceEntry, candidate: EvidenceEntry, input: CompareInput): Pick<Item, "verdict" | "detail" | "judged"> & { diff?: string } {
  const basePath = join(input.base.dir, base.file);
  const candidatePath = join(input.candidate.dir, candidate.file);
  if (base.kind === "memory") {
    const before = privateMiB(basePath);
    const now = privateMiB(candidatePath);
    const key = `${base.scenario}/${base.name}`;
    if (before === null || now === null) {
      const which = before === null && now === null ? "either build" : before === null ? "the base" : "the candidate";
      return { verdict: "changed", detail: `the memory reading of ${which} is unreadable (it holds no number), so memory cannot be judged` };
    }
    const budget = input.memoryBudgetMiB?.[key];
    const readings = `base ${before.toFixed(1)} MiB, candidate ${now.toFixed(1)} MiB`;
    if (budget === undefined) return { verdict: "same", judged: false, detail: `no budget is recorded for ${key}, so memory was not judged (${readings})` };
    return now > budget
      ? { verdict: "changed", detail: `the app uses more memory than the recorded budget of ${budget} MiB (${readings})` }
      : { verdict: "same", detail: `within the recorded budget of ${budget} MiB (${readings})` };
  }
  if (base.sha256 === candidate.sha256) return { verdict: "same", detail: "identical" };
  if (base.kind === "screenshot") return compareScreenshots(base, readFileSync(basePath), readFileSync(candidatePath), input);
  return { verdict: "changed", detail: lineDifference(readFileSync(basePath, "utf8"), readFileSync(candidatePath, "utf8")) };
}

function compareScenario(scenario: string, input: CompareInput): ScenarioVerdict {
  const items: Item[] = [];
  const inBase = new Map(input.base.run.entries.filter((e) => e.scenario === scenario).map((e) => [e.name, e]));
  const inCandidate = new Map(input.candidate.run.entries.filter((e) => e.scenario === scenario).map((e) => [e.name, e]));
  for (const name of [...new Set([...inBase.keys(), ...inCandidate.keys()])].sort(byName)) {
    const before = inBase.get(name);
    const after = inCandidate.get(name);
    if (before && after) {
      const { verdict, detail, diff, judged } = compareEntry(before, after, input);
      items.push({ name, kind: before.kind, verdict, detail, ...(judged === false ? { judged } : {}), files: { base: before.file, candidate: after.file, ...(diff ? { diff } : {}) } });
    } else if (before) {
      items.push({ name, kind: before.kind, verdict: "missing", detail: "the candidate no longer records this", files: { base: before.file } });
    } else if (after) {
      items.push({ name, kind: after.kind, verdict: "new", detail: "only the candidate records this", files: { candidate: after.file } });
    }
  }

  const checksBase = new Map(input.base.run.checks.filter((c) => c.scenario === scenario).map((c) => [c.name, c]));
  const checksCandidate = new Map(input.candidate.run.checks.filter((c) => c.scenario === scenario).map((c) => [c.name, c]));
  for (const name of [...new Set([...checksBase.keys(), ...checksCandidate.keys()])].sort(byName)) {
    const before = checksBase.get(name);
    const after = checksCandidate.get(name);
    const files = { base: before ? "run.json" : undefined, candidate: after ? "run.json" : undefined };
    const present = Object.fromEntries(Object.entries(files).filter(([, v]) => v !== undefined)) as Item["files"];
    if (before && after) {
      const verdict: ItemVerdict = before.ok === after.ok ? "same" : "changed";
      const detail = before.ok && after.ok ? "passes in both builds" : !before.ok && !after.ok ? FAILS_IN_BOTH : before.ok ? "passed before and now fails" : "failed before and now passes";
      items.push({ name, kind: "check", verdict, detail, files: present });
    } else if (before) {
      items.push({ name, kind: "check", verdict: "missing", detail: "the candidate no longer makes this check", files: present });
    } else if (after) {
      items.push({ name, kind: "check", verdict: "new", detail: "only the candidate makes this check", files: present });
    }
  }

  const hasBase = input.base.run.scenarios.includes(scenario) || inBase.size > 0 || checksBase.size > 0;
  const hasCandidate = input.candidate.run.scenarios.includes(scenario) || inCandidate.size > 0 || checksCandidate.size > 0;
  const verdict = !hasBase ? "new" : !hasCandidate ? "missing" : items.some((i) => i.verdict !== "same") ? "changed" : "same";
  return { scenario, verdict, items };
}

export function compareBuilds(input: CompareInput): Comparison {
  const ids = new Set<string>([...input.base.run.scenarios, ...input.candidate.run.scenarios]);
  for (const run of [input.base.run, input.candidate.run]) for (const e of run.entries) ids.add(e.scenario);
  const scenarios = [...ids].sort(byName).map((id) => compareScenario(id, input));

  const features = input.inventory.features.map((f): FeatureVerdict => {
    const found = f.scenario === null ? undefined : scenarios.find((s) => s.scenario === f.scenario);
    return {
      id: f.id,
      area: f.area,
      risk: f.risk,
      scenario: f.scenario,
      verdict: found ? found.verdict : "uncovered",
      unjudged: found ? found.items.filter((i) => i.judged === false).length : 0
    };
  });
  const counts: Record<Verdict, number> = { same: 0, changed: 0, new: 0, missing: 0, uncovered: 0 };
  for (const f of features) counts[f.verdict] += 1;
  const failingInBoth = scenarios.flatMap((s) => s.items.filter((i) => i.kind === "check" && i.verdict === "same" && i.detail === FAILS_IN_BOTH).map((i) => `${s.scenario}: ${i.name}`));
  return { base: input.base.run.build.sha, candidate: input.candidate.run.build.sha, features, scenarios, counts, failingInBoth };
}

/**
 * 0 when something was compared and nothing changed (uncovered features do not count either way), 1 when a feature or a
 * scenario changed, is new or is gone (a scenario no feature names still counts) or a check fails in both builds (two
 * broken runs that fail alike are not a clean pair), 2 when nothing was compared at all: two runs that recorded nothing
 * agree about nothing, and must not read as "nothing changed".
 */
export function exitCodeFor(comparison: Comparison): 0 | 1 | 2 {
  if (comparison.scenarios.every((s) => s.items.length === 0)) return 2;
  const { changed, new: added, missing } = comparison.counts;
  return changed + added + missing === 0 && comparison.failingInBoth.length === 0 && comparison.scenarios.every((s) => s.verdict === "same") ? 0 : 1;
}

const FEATURE_WORDS: Record<Verdict, string> = {
  same: "worked as before: every piece of evidence is the same",
  changed: "changed: something it records is different",
  new: "is new: only the candidate runs it",
  missing: "is gone: only the base ran it",
  uncovered: "was not compared: no scenario drives it yet, so nothing says whether it still works"
};

function evidenceNote(files: Item["files"]): string {
  const parts: string[] = [];
  if (files.base) parts.push(`base ${files.base}`);
  if (files.candidate) parts.push(`candidate ${files.candidate}`);
  if (files.diff) parts.push(`diff ${files.diff}`);
  return `[evidence: ${parts.join(", ")}]`;
}

/** The report, one sentence per verdict, each list line ending with the evidence it came from. */
export function renderReport(comparison: Comparison): string {
  const lines: string[] = [];
  lines.push(`Behavior report: base ${comparison.base ?? "unknown"}, candidate ${comparison.candidate ?? "unknown"}`);
  lines.push("");
  const c = comparison.counts;
  lines.push(
    `${plural(comparison.features.length, "feature")} in the inventory: ${c.same} unchanged, ${c.changed} changed, ${c.new} new, ${c.missing} gone, ${c.uncovered} not compared because no scenario covers ${c.uncovered === 1 ? "it" : "them"}.`
  );
  if (comparison.failingInBoth.length > 0) {
    const n = comparison.failingInBoth.length;
    lines.push(`${n === 1 ? "1 check fails" : `${n} checks fail`} in both builds, so ${n === 1 ? "it is" : "they are"} not a change between them and not a pass either: ${comparison.failingInBoth.join("; ")}.`);
  }
  lines.push("");
  lines.push("Features");
  for (const f of comparison.features) {
    const where = f.scenario === null ? "behavior/inventory.json" : `base ${f.scenario}/, candidate ${f.scenario}/`;
    const caveat = f.unjudged > 0 ? ` (${plural(f.unjudged, "memory reading")} ${f.unjudged === 1 ? "was" : "were"} not judged)` : "";
    lines.push(`- ${f.id} (${f.area}, ${f.risk} risk) ${FEATURE_WORDS[f.verdict]}${f.verdict === "same" ? caveat : ""} [evidence: ${where}]`);
  }
  lines.push("");
  lines.push("Scenarios");
  for (const s of comparison.scenarios) {
    const compared = s.items.length;
    const different = s.items.filter((i) => i.verdict !== "same");
    const unjudged = s.items.filter((i) => i.judged === false).length;
    const body =
      s.verdict === "same"
        ? unjudged === 0
          ? `all ${compared} pieces of evidence and checks are as before`
          : `${compared - unjudged} of ${compared} pieces of evidence and checks are as before; ${plural(unjudged, "memory reading")} ${unjudged === 1 ? "was" : "were"} not judged (no budget is recorded for ${unjudged === 1 ? "it" : "them"})`
        : s.verdict === "new"
          ? "only the candidate runs it"
          : s.verdict === "missing"
            ? "only the base ran it"
            : `${different.length} of ${compared} differ`;
    lines.push(`- scenario ${s.scenario}: ${s.verdict} - ${body} [evidence: base ${s.scenario}/, candidate ${s.scenario}/]`);
  }
  const differences = comparison.scenarios.flatMap((s) => s.items.filter((i) => i.verdict !== "same").map((i) => ({ scenario: s.scenario, item: i })));
  if (differences.length > 0) {
    lines.push("");
    lines.push("What differs");
    for (const { scenario, item } of differences) {
      lines.push(`- ${scenario} / ${item.name}: ${item.verdict} - ${item.detail} ${evidenceNote(item.files)}`);
    }
  }
  return `${lines.join("\n")}\n`;
}
