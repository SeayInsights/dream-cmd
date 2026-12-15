// The comparison of two runs, on runs written to a real temporary folder by the real recorder. A verdict is one of same,
// changed, new, missing or uncovered; the report is one sentence per verdict, each naming the evidence it came from.
import { mkdtempSync, readFileSync, existsSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { PNG } from "pngjs";
import { afterEach, describe, expect, it } from "vitest";
import type { Feature, Inventory } from "./inventory.ts";
import { compareBuilds, exitCodeFor, renderReport, type Comparison } from "./lib/compare.ts";
import { createRecorder, type Run } from "./lib/evidence.ts";

const dirs: string[] = [];
afterEach(() => {
  for (const d of dirs.splice(0)) rmSync(d, { recursive: true, force: true });
});
const temp = () => {
  const d = mkdtempSync(join(tmpdir(), "compare-test-"));
  dirs.push(d);
  return d;
};

function png(width: number, height: number, paint: (x: number, y: number) => [number, number, number] = () => [255, 255, 255]): Uint8Array {
  const image = new PNG({ width, height });
  for (let y = 0; y < height; y++) {
    for (let x = 0; x < width; x++) {
      const [r, g, b] = paint(x, y);
      const i = (y * width + x) * 4;
      image.data[i] = r;
      image.data[i + 1] = g;
      image.data[i + 2] = b;
      image.data[i + 3] = 255;
    }
  }
  return PNG.sync.write(image);
}

interface Spec {
  evidence?: Array<{ scenario: string; name: string; kind: "screenshot" | "text" | "a11y" | "calls" | "memory"; data: unknown }>;
  checks?: Array<{ scenario: string; name: string; ok: boolean }>;
  sha?: string;
}

function makeRun(spec: Spec): { run: Run; dir: string } {
  const dir = temp();
  const recorder = createRecorder(dir);
  for (const e of spec.evidence ?? []) recorder.record(e.scenario, e.name, e.kind, e.data);
  for (const c of spec.checks ?? []) recorder.check(c.scenario, c.name, c.ok);
  const scenarios = [...new Set([...(spec.evidence ?? []).map((e) => e.scenario), ...(spec.checks ?? []).map((c) => c.scenario)])].sort();
  const run = recorder.finish({
    build: { sha: spec.sha ?? "abc1234", identifier: "com.test.behavior" },
    scenarios,
    volatile: { startedAt: "t0", finishedAt: "t1", outDir: dir, exe: "x.exe" }
  });
  return { run, dir };
}

const feature = (id: string, scenario: string | null, risk: Feature["risk"] = "medium"): Feature => ({
  id,
  area: "Area",
  covers: [`command:${id.replace(/-/g, "_")}`],
  reached: "somehow",
  fixture: null,
  evidence: ["text"],
  risk,
  scenario
});
const inventory = (features: Feature[]): Inventory => ({ version: 1, features, excluded: [] });

const baseSpec: Spec = {
  sha: "aaaaaaa",
  evidence: [
    { scenario: "files", name: "tree", kind: "text", data: "src\nsrc/a.ts\nREADME.md\n" },
    { scenario: "files", name: "calls", kind: "calls", data: [{ command: "fs_list", ok: true }] },
    { scenario: "files", name: "shot", kind: "screenshot", data: png(8, 8) }
  ],
  checks: [{ scenario: "files", name: "the tree lists the folder", ok: true }]
};
const inv = inventory([feature("files-open-folder", "files"), feature("audit-repair", null, "high")]);

function compare(base: Spec, candidate: Spec, extra: Partial<Parameters<typeof compareBuilds>[0]> = {}): { result: Comparison; out: string } {
  const out = temp();
  const b = makeRun(base);
  const c = makeRun(candidate);
  return { result: compareBuilds({ base: b, candidate: c, inventory: inv, diffDir: out, ...extra }), out };
}

const scenarioOf = (c: Comparison, id: string) => c.scenarios.find((s) => s.scenario === id)!;
const itemOf = (c: Comparison, scenario: string, name: string) => scenarioOf(c, scenario).items.find((i) => i.name === name)!;

describe("compareBuilds: the verdicts", () => {
  it("says same for every scenario and feature when the two runs hold the same evidence", () => {
    const { result } = compare(baseSpec, { ...baseSpec, sha: "bbbbbbb" });
    expect(scenarioOf(result, "files").verdict).toBe("same");
    expect(result.features.find((f) => f.id === "files-open-folder")!.verdict).toBe("same");
    expect(result.base).toBe("aaaaaaa");
    expect(result.candidate).toBe("bbbbbbb");
  });

  it("says uncovered for a feature no scenario drives, and does not call it same", () => {
    const { result } = compare(baseSpec, baseSpec);
    const f = result.features.find((x) => x.id === "audit-repair")!;
    expect(f.verdict).toBe("uncovered");
    expect(result.counts.uncovered).toBe(1);
    expect(result.counts.same).toBe(1);
  });

  it("says changed when a piece of text differs, naming the lines that went and the lines that came", () => {
    const { result } = compare(baseSpec, {
      ...baseSpec,
      evidence: baseSpec.evidence!.map((e) => (e.name === "tree" ? { ...e, data: "src\nsrc/b.ts\nREADME.md\n" } : e))
    });
    expect(scenarioOf(result, "files").verdict).toBe("changed");
    const item = itemOf(result, "files", "tree");
    expect(item.verdict).toBe("changed");
    expect(item.detail).toMatch(/1 line gone \(.*src\/a\.ts.*\)/);
    expect(item.detail).toMatch(/1 line added \(.*src\/b\.ts.*\)/);
    expect(item.files.base).toBe("files/tree.txt");
    expect(item.files.candidate).toBe("files/tree.txt");
  });

  it("says changed, and says the lines are the same but in another order, when only the order differs", () => {
    const { result } = compare(baseSpec, {
      ...baseSpec,
      evidence: baseSpec.evidence!.map((e) => (e.name === "tree" ? { ...e, data: "README.md\nsrc\nsrc/a.ts\n" } : e))
    });
    const item = itemOf(result, "files", "tree");
    expect(item.verdict).toBe("changed");
    expect(item.detail).toMatch(/different order/);
  });

  it("says changed when a call the page made is gone", () => {
    const { result } = compare(baseSpec, {
      ...baseSpec,
      evidence: baseSpec.evidence!.map((e) => (e.name === "calls" ? { ...e, data: [] } : e))
    });
    expect(itemOf(result, "files", "calls").verdict).toBe("changed");
  });

  it("says a piece of evidence the candidate no longer records is missing, and the scenario changed", () => {
    const { result } = compare(baseSpec, { ...baseSpec, evidence: baseSpec.evidence!.filter((e) => e.name !== "tree") });
    expect(itemOf(result, "files", "tree").verdict).toBe("missing");
    expect(scenarioOf(result, "files").verdict).toBe("changed");
  });

  it("says a piece of evidence only the candidate records is new, and the scenario changed", () => {
    const { result } = compare(baseSpec, {
      ...baseSpec,
      evidence: [...baseSpec.evidence!, { scenario: "files", name: "extra", kind: "text", data: "more" }]
    });
    expect(itemOf(result, "files", "extra").verdict).toBe("new");
    expect(scenarioOf(result, "files").verdict).toBe("changed");
  });

  it("says a scenario only the candidate has is new, and one only the base has is missing", () => {
    const both = compare(baseSpec, { ...baseSpec, evidence: [...baseSpec.evidence!, { scenario: "audit", name: "a", kind: "text", data: "x" }] });
    expect(scenarioOf(both.result, "audit").verdict).toBe("new");
    const gone = compare({ ...baseSpec, evidence: [...baseSpec.evidence!, { scenario: "audit", name: "a", kind: "text", data: "x" }] }, baseSpec);
    expect(scenarioOf(gone.result, "audit").verdict).toBe("missing");
  });

  it("says changed when a check that passed now fails, and says so in words", () => {
    const { result } = compare(baseSpec, { ...baseSpec, checks: [{ scenario: "files", name: "the tree lists the folder", ok: false }] });
    const item = itemOf(result, "files", "the tree lists the folder");
    expect(item.verdict).toBe("changed");
    expect(item.detail).toMatch(/passed.*now fails/i);
  });

  it("says a check only the base makes is missing, and one only the candidate makes is new", () => {
    const base: Spec = { ...baseSpec, checks: [...baseSpec.checks!, { scenario: "files", name: "only the base checks this", ok: true }] };
    const candidate: Spec = { ...baseSpec, checks: [...baseSpec.checks!, { scenario: "files", name: "only the candidate checks this", ok: true }] };
    const { result } = compare(base, candidate);
    expect(itemOf(result, "files", "only the base checks this").verdict).toBe("missing");
    expect(itemOf(result, "files", "only the candidate checks this").verdict).toBe("new");
    expect(scenarioOf(result, "files").verdict).toBe("changed");
  });

  it("lists scenarios and the items in a scenario in name order, whatever order the runs recorded them in", () => {
    const { result } = compare(
      { ...baseSpec, evidence: [{ scenario: "files", name: "z", kind: "text", data: "1" }, { scenario: "audit", name: "b", kind: "text", data: "1" }, { scenario: "audit", name: "a", kind: "text", data: "1" }] },
      { ...baseSpec, evidence: [{ scenario: "files", name: "z", kind: "text", data: "1" }, { scenario: "audit", name: "b", kind: "text", data: "1" }, { scenario: "audit", name: "a", kind: "text", data: "1" }] }
    );
    expect(result.scenarios.map((s) => s.scenario)).toEqual(["audit", "files"]);
    expect(scenarioOf(result, "audit").items.map((i) => i.name)).toEqual(["a", "b"]);
  });

  it("says changed when a check that failed now passes, and says so in words", () => {
    const { result } = compare({ ...baseSpec, checks: [{ scenario: "files", name: "the tree lists the folder", ok: false }] }, baseSpec);
    const item = itemOf(result, "files", "the tree lists the folder");
    expect(item.verdict).toBe("changed");
    expect(item.detail).toMatch(/failed before.*now passes/i);
  });

  it("does not call a check that failed in both builds changed, but says it failed in both", () => {
    const failing: Spec = { ...baseSpec, checks: [{ scenario: "files", name: "the tree lists the folder", ok: false }] };
    const { result } = compare(failing, failing);
    const item = itemOf(result, "files", "the tree lists the folder");
    expect(item.verdict).toBe("same");
    expect(item.detail).toMatch(/fails in both/i);
  });

  it("says a feature is missing when its scenario ran only in the base, and new when it runs only in the candidate", () => {
    const audit = { scenario: "audit", name: "a", kind: "text" as const, data: "x" };
    const withAudit: Spec = { ...baseSpec, evidence: [...baseSpec.evidence!, audit] };
    const only = inventory([feature("audit-verify-log", "audit")]);
    const gone = compare(withAudit, baseSpec, { inventory: only }).result;
    expect(gone.features[0]!.verdict).toBe("missing");
    expect(gone.counts.missing).toBe(1);
    const added = compare(baseSpec, withAudit, { inventory: only }).result;
    expect(added.features[0]!.verdict).toBe("new");
    expect(added.counts.new).toBe(1);
  });

  it("lists the checks that fail in both builds, so a regression already in the base is not hidden", () => {
    const failing: Spec = { ...baseSpec, checks: [{ scenario: "files", name: "the tree lists the folder", ok: false }] };
    expect(compare(failing, failing).result.failingInBoth).toEqual(["files: the tree lists the folder"]);
    expect(compare(baseSpec, baseSpec).result.failingInBoth).toEqual([]);
    expect(renderReport(compare(failing, failing).result)).toContain("1 check fails in both builds");
    expect(renderReport(compare(baseSpec, baseSpec).result)).not.toContain("fails in both builds");
  });

  it("gives a feature the verdict of its scenario", () => {
    const { result } = compare(baseSpec, { ...baseSpec, checks: [{ scenario: "files", name: "the tree lists the folder", ok: false }] });
    expect(result.features.find((f) => f.id === "files-open-folder")!.verdict).toBe("changed");
    expect(result.counts.changed).toBe(1);
  });
});

describe("compareBuilds: screenshots", () => {
  const shot = (data: Uint8Array): Spec => ({ ...baseSpec, evidence: baseSpec.evidence!.map((e) => (e.name === "shot" ? { ...e, data } : e)) });
  const onePixel = (x0: number, y0: number) => png(8, 8, (x, y) => (x === x0 && y === y0 ? [0, 0, 0] : [255, 255, 255]));

  it("counts the pixels that differ, and writes an image of where", () => {
    const { result, out } = compare(shot(png(8, 8)), shot(onePixel(3, 4)));
    const item = itemOf(result, "files", "shot");
    expect(item.verdict).toBe("changed");
    expect(item.detail).toMatch(/1 pixel/);
    expect(item.files.diff).toBeDefined();
    expect(existsSync(join(out, item.files.diff!))).toBe(true);
    const diff = PNG.sync.read(readFileSync(join(out, item.files.diff!)));
    expect([diff.width, diff.height]).toEqual([8, 8]);
  });

  it("sees a one-step difference in one colour channel: a pixel that is nearly the same colour still differs", () => {
    const faint = png(8, 8, (x, y) => (x === 2 && y === 2 ? [254, 255, 255] : [255, 255, 255]));
    const item = itemOf(compare(shot(png(8, 8)), shot(faint)).result, "files", "shot");
    expect(item.verdict).toBe("changed");
    expect(item.detail).toMatch(/1 pixel/);
  });

  it("says same, with no diff image, when the bytes are identical", () => {
    const { result } = compare(shot(png(8, 8)), shot(png(8, 8)));
    const item = itemOf(result, "files", "shot");
    expect(item.verdict).toBe("same");
    expect(item.files.diff).toBeUndefined();
  });

  it("ignores a difference inside a masked region, and reports one outside it", () => {
    const masks = { "files/shot": [{ x: 0, y: 0, width: 4, height: 8 }] };
    const inside = compare(shot(png(8, 8)), shot(onePixel(1, 1)), { masks });
    expect(itemOf(inside.result, "files", "shot").verdict).toBe("same");
    const outside = compare(shot(png(8, 8)), shot(onePixel(6, 1)), { masks });
    expect(itemOf(outside.result, "files", "shot").verdict).toBe("changed");
  });

  it("hides exactly the masked rectangle: a pixel just outside any of its four edges still counts", () => {
    const masks = { "files/shot": [{ x: 2, y: 2, width: 3, height: 3 }] };
    const at = (x: number, y: number) => itemOf(compare(shot(png(8, 8)), shot(onePixel(x, y)), { masks }).result, "files", "shot").verdict;
    for (const [x, y] of [[2, 2], [4, 4], [3, 3]] as const) expect(at(x, y)).toBe("same");
    for (const [x, y] of [[1, 3], [5, 3], [3, 1], [3, 5]] as const) expect(at(x, y)).toBe("changed");
  });

  it("does not let a mask wider than the image spill into the next rows", () => {
    // 20 wide from x=4 on an 8-wide image: it must stop at the right edge of row 1, not cover row 2
    const masks = { "files/shot": [{ x: 4, y: 1, width: 20, height: 1 }] };
    const at = (x: number, y: number) => itemOf(compare(shot(png(8, 8)), shot(onePixel(x, y)), { masks }).result, "files", "shot").verdict;
    expect(at(6, 1)).toBe("same");
    expect(at(1, 2)).toBe("changed");
    expect(at(5, 2)).toBe("changed");
  });

  it("counts an anti-aliased edge pixel as different: a text edge that moved is a change", () => {
    const edge = (middle: number) => png(8, 8, (x, y) => (x === 3 && y === 3 ? [middle, middle, middle] : x < 4 ? [0, 0, 0] : [255, 255, 255]));
    const base = shot(edge(0));
    const item = itemOf(compare(base, shot(edge(128))).result, "files", "shot");
    expect(item.verdict).toBe("changed");
    expect(item.detail).toMatch(/1 pixel/);
  });

  it("says changed, not an error, when a screenshot cannot be read, and still compares everything else", () => {
    const garbage = shot(new Uint8Array([1, 2, 3, 4]));
    const { result } = compare(shot(png(8, 8)), garbage);
    const item = itemOf(result, "files", "shot");
    expect(item.verdict).toBe("changed");
    expect(item.detail).toMatch(/could not be read/);
    expect(itemOf(result, "files", "tree").verdict).toBe("same");
  });

  it("says changed, with both sizes, when the screenshots are not the same size", () => {
    const { result } = compare(shot(png(8, 8)), shot(png(8, 12)));
    const item = itemOf(result, "files", "shot");
    expect(item.verdict).toBe("changed");
    expect(item.detail).toContain("8x8");
    expect(item.detail).toContain("8x12");
  });

  it("allows a stated number of differing pixels and not one more", () => {
    const base = shot(png(8, 8));
    const two = png(8, 8, (x, y) => ((x === 1 && y === 1) || (x === 2 && y === 2) ? [0, 0, 0] : [255, 255, 255]));
    expect(itemOf(compare(base, shot(two), { maxDiffPixels: 2 }).result, "files", "shot").verdict).toBe("same");
    expect(itemOf(compare(base, shot(two), { maxDiffPixels: 1 }).result, "files", "shot").verdict).toBe("changed");
  });
});

describe("compareBuilds: memory", () => {
  const mem = (mib: number): Spec => ({
    ...baseSpec,
    evidence: [...baseSpec.evidence!, { scenario: "files", name: "end", kind: "memory", data: { privateWorkingSet: mib * 1024 * 1024 } }]
  });

  it("says same when the candidate is under the recorded budget, even if it is larger than the base", () => {
    const { result } = compare(mem(130), mem(150), { memoryBudgetMiB: { "files/end": 180 } });
    const item = itemOf(result, "files", "end");
    expect(item.verdict).toBe("same");
    expect(item.detail).toContain("130");
    expect(item.detail).toContain("150");
    expect(scenarioOf(result, "files").verdict).toBe("same");
  });

  it("says same when the candidate is exactly at the budget, and changed one MiB over", () => {
    expect(itemOf(compare(mem(130), mem(180), { memoryBudgetMiB: { "files/end": 180 } }).result, "files", "end").verdict).toBe("same");
    expect(itemOf(compare(mem(130), mem(181), { memoryBudgetMiB: { "files/end": 180 } }).result, "files", "end").verdict).toBe("changed");
  });

  it("says changed when the candidate is over the budget, naming the budget", () => {
    const { result } = compare(mem(130), mem(200), { memoryBudgetMiB: { "files/end": 180 } });
    const item = itemOf(result, "files", "end");
    expect(item.verdict).toBe("changed");
    expect(item.detail).toContain("180");
    expect(scenarioOf(result, "files").verdict).toBe("changed");
  });

  it("does not judge memory it has no budget for, says so, and does not let the report call it as before", () => {
    const { result } = compare(mem(130), mem(500));
    const item = itemOf(result, "files", "end");
    expect(item.verdict).toBe("same");
    expect(item.detail).toMatch(/no budget/i);
    expect(item.judged).toBe(false);
    const text = renderReport(result);
    expect(text).toContain("1 memory reading was not judged");
    expect(text).not.toMatch(/all \d+ pieces of evidence and checks are as before/);
    expect(result.features.find((f) => f.id === "files-open-folder")!.unjudged).toBe(1);
    expect(text.split("\n").find((l) => l.includes("files-open-folder"))).toMatch(/not judged/);
  });

  it("says changed, not within budget, when the candidate's memory reading is not a number", () => {
    const broken: Spec = { ...baseSpec, evidence: [...baseSpec.evidence!, { scenario: "files", name: "end", kind: "memory", data: { error: "counters unavailable" } }] };
    const item = itemOf(compare(mem(130), broken, { memoryBudgetMiB: { "files/end": 180 } }).result, "files", "end");
    expect(item.verdict).toBe("changed");
    expect(item.detail).toMatch(/unreadable/i);
    const brokenBase = itemOf(compare(broken, mem(130), { memoryBudgetMiB: { "files/end": 180 } }).result, "files", "end");
    expect(brokenBase.verdict).toBe("changed");
  });
});

describe("renderReport", () => {
  const changed = () =>
    compare(baseSpec, {
      ...baseSpec,
      sha: "bbbbbbb",
      evidence: baseSpec.evidence!.map((e) => (e.name === "tree" ? { ...e, data: "src\nsrc/b.ts\n" } : e)),
      checks: [{ scenario: "files", name: "the tree lists the folder", ok: false }]
    }).result;

  it("is the same words every time for the same comparison", () => {
    const c = changed();
    expect(renderReport(c)).toBe(renderReport(c));
  });

  it("names both commits, and says plainly what changed, what stayed the same and what no scenario covers", () => {
    const text = renderReport(changed());
    expect(text).toContain("aaaaaaa");
    expect(text).toContain("bbbbbbb");
    expect(text).toMatch(/files-open-folder.*changed/i);
    expect(text).toMatch(/audit-repair.*(no scenario|not covered|uncovered)/i);
  });

  it("ends every sentence about a piece of evidence with the file it came from", () => {
    const lines = renderReport(changed())
      .split("\n")
      .filter((l) => l.startsWith("- "));
    expect(lines.length).toBeGreaterThan(0);
    for (const line of lines) expect(line).toMatch(/\[evidence: [^\]]+\]\s*$/);
    expect(lines.some((l) => l.includes("files/tree.txt"))).toBe(true);
  });

  it("names the diff image in the line about a screenshot that changed", () => {
    const { result } = compare(
      { ...baseSpec, evidence: baseSpec.evidence!.map((e) => (e.name === "shot" ? { ...e, data: png(8, 8) } : e)) },
      { ...baseSpec, evidence: baseSpec.evidence!.map((e) => (e.name === "shot" ? { ...e, data: png(8, 8, (x, y) => (x === 1 && y === 1 ? [0, 0, 0] : [255, 255, 255])) } : e)) }
    );
    const line = renderReport(result).split("\n").find((l) => l.includes("files / shot"))!;
    expect(line).toContain("diff files/shot.diff.png");
  });

  it("says how many pieces of evidence and checks a scenario that is the same held", () => {
    const text = renderReport(compare(baseSpec, baseSpec).result);
    expect(text).toContain("scenario files: same - all 4 pieces of evidence and checks are as before");
  });

  it("says a feature nothing drives is not covered, and never reports it as passing", () => {
    const text = renderReport(compare(baseSpec, baseSpec).result);
    const line = text.split("\n").find((l) => l.includes("audit-repair"))!;
    expect(line).not.toMatch(/\bsame\b|passed|unchanged/i);
  });

  it("writes no sentence that no verdict produced: every list line names a feature, a scenario or a piece of evidence of the comparison", () => {
    const c = changed();
    const names = new Set<string>([...c.features.map((f) => f.id), ...c.scenarios.flatMap((s) => [s.scenario, ...s.items.map((i) => i.name)])]);
    for (const line of renderReport(c).split("\n").filter((l) => l.startsWith("- "))) {
      expect([...names].some((n) => line.includes(n))).toBe(true);
    }
  });
});

describe("a comparison round trip", () => {
  it("is plain data: it survives JSON, so compare.json is the whole comparison", () => {
    const { result } = compare(baseSpec, baseSpec);
    const path = join(temp(), "compare.json");
    writeFileSync(path, JSON.stringify(result));
    expect(JSON.parse(readFileSync(path, "utf8"))).toEqual(result);
  });
});

describe("the recorded memory budget", () => {
  const read = (path: string) => JSON.parse(readFileSync(join(import.meta.dirname, path), "utf8"));
  const budget = read("memory-budget.json") as { headroom: number; mib: Record<string, number> };
  const record = read("../docs/measurements/2026-12-15-behavior-stability.json") as Record<"beforeFix" | "afterFix", { memory: Array<{ at: string; maxMiB: number }> }>;

  it("is the largest reading in the measurement at each point, times the stated headroom, rounded up", () => {
    const largest = new Map<string, number>();
    for (const run of [record.beforeFix, record.afterFix]) for (const m of run.memory) largest.set(m.at, Math.max(largest.get(m.at) ?? 0, m.maxMiB));
    expect(Object.keys(budget.mib).sort()).toEqual([...largest.keys()].sort());
    for (const [at, max] of largest) expect(budget.mib[at]).toBe(Math.ceil(max * budget.headroom));
  });
});

describe("exitCodeFor", () => {
  const scenario = (verdict: "same" | "changed" | "new" | "missing", items = 2) => ({ scenario: "files", verdict, items: Array.from({ length: items }, (_, i) => ({ name: `n${i}`, kind: "text" as const, verdict: "same" as const, detail: "", files: {} })) });
  const comparison = (over: Partial<Comparison> = {}): Comparison => ({
    base: "a",
    candidate: "b",
    features: [],
    scenarios: [scenario("same")],
    counts: { same: 6, changed: 0, new: 0, missing: 0, uncovered: 7 },
    failingInBoth: [],
    ...over
  });

  it("is 0 when something was compared and nothing changed, whatever is uncovered", () => {
    expect(exitCodeFor(comparison())).toBe(0);
    expect(exitCodeFor(comparison({ counts: { same: 0, changed: 0, new: 0, missing: 0, uncovered: 13 } }))).toBe(0);
  });

  it("is 1 when a feature changed, is new or is gone", () => {
    for (const k of ["changed", "new", "missing"] as const) expect(exitCodeFor(comparison({ counts: { same: 6, changed: 0, new: 0, missing: 0, uncovered: 7, [k]: 1 } }))).toBe(1);
  });

  it("is 1 when a scenario changed that no feature names, so a new scenario cannot change without a trace in the exit code", () => {
    for (const v of ["changed", "new", "missing"] as const) expect(exitCodeFor(comparison({ scenarios: [scenario("same"), scenario(v)] }))).toBe(1);
  });

  it("is 1, not 0, when a check fails in both builds: two broken runs that fail alike are not a clean pair", () => {
    expect(exitCodeFor(comparison({ failingInBoth: ["files: the scenario ran to its end"] }))).toBe(1);
  });

  it("is 2, not 0, when nothing was compared: no scenario at all, or scenarios with no evidence and no checks", () => {
    expect(exitCodeFor(comparison({ scenarios: [] }))).toBe(2);
    expect(exitCodeFor(comparison({ scenarios: [scenario("same", 0)] }))).toBe(2);
  });
});

