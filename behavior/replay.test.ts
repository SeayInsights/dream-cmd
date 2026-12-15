// Replaying known defects: each is a small change to the source that puts back a defect this project once had (or a
// property a past work order was built to guarantee). A comparison of the clean build against the broken one must say
// the scenario the defect touches changed. These tests hold the definitions to the source tree, so a defect whose code
// moved fails here instead of quietly replaying nothing, and hold the recorded result of really replaying them.
import { existsSync, readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { describe, expect, it } from "vitest";
import type { Comparison } from "./lib/compare.ts";
import { DEFECTS, applyDefect, judgeReplay, type Defect } from "./lib/defects.ts";
import { prepareFor, replayExitCode } from "./replay.ts";
import { scenarioIds } from "./scenarios/index.ts";

const ROOT = resolve(import.meta.dirname, "..");
const read = (file: string) => readFileSync(join(ROOT, file), "utf8");
const count = (text: string, part: string) => text.split(part).length - 1;

describe("the defects", () => {
  it("are at least three, each with its own id, a history, and a scenario that exists", () => {
    expect(DEFECTS.length).toBeGreaterThanOrEqual(3);
    expect(new Set(DEFECTS.map((d) => d.id)).size).toBe(DEFECTS.length);
    for (const d of DEFECTS) {
      expect(d.history.length).toBeGreaterThan(20);
      expect((scenarioIds as readonly string[]).includes(d.expect.scenario)).toBe(true);
      expect(d.find).not.toBe(d.replace);
    }
  });

  it.each(DEFECTS.map((d) => [d.id, d] as const))("%s: the code it replaces is in the source exactly once", (_id, d) => {
    expect(existsSync(join(ROOT, d.file))).toBe(true);
    const text = read(d.file).replace(/\r\n/g, "\n");
    expect(count(text, d.find.replace(/\r\n/g, "\n"))).toBe(1);
  });

  it.each(DEFECTS.map((d) => [d.id, d] as const))("%s: applying it changes the file and nothing else", (_id, d) => {
    const before = read(d.file);
    const after = applyDefect(before, d);
    expect(after).not.toBe(before);
    // only the replaced code moved: the file is longer or shorter by exactly the difference between the two texts
    const eol = before.includes("\r\n") ? "\r\n" : "\n";
    const as = (text: string) => text.split("\n").join(eol);
    expect(after.length - before.length).toBe(as(d.replace).length - as(d.find).length);
    expect(after.startsWith(before.slice(0, before.indexOf(as(d.find))))).toBe(true);
    expect(after.endsWith(before.slice(before.indexOf(as(d.find)) + as(d.find).length))).toBe(true);
  });
});

describe("applyDefect", () => {
  const defect: Defect = { id: "x", history: "a defect from the history of the project", file: "f", find: "a\nb", replace: "a\nc", expect: { scenario: "files" } };

  it("matches the code whatever line endings the file has, and keeps them", () => {
    expect(applyDefect("x\r\na\r\nb\r\ny\r\n", defect)).toBe("x\r\na\r\nc\r\ny\r\n");
    expect(applyDefect("x\na\nb\ny\n", defect)).toBe("x\na\nc\ny\n");
  });

  it("refuses when the code is not there, and when it is there twice", () => {
    expect(() => applyDefect("nothing\n", defect)).toThrow(/not found/);
    expect(() => applyDefect("a\nb\na\nb\n", defect)).toThrow(/more than once/);
  });
});

describe("judgeReplay", () => {
  const comparison = (verdicts: Record<string, "same" | "changed" | "new" | "missing">): Comparison => ({
    base: "a",
    candidate: "b",
    features: [],
    scenarios: Object.entries(verdicts).map(([scenario, verdict]) => ({ scenario, verdict, items: verdict === "changed" ? [{ name: "n", kind: "text" as const, verdict: "changed" as const, detail: "d", files: {} }] : [] })),
    counts: { same: 0, changed: 0, new: 0, missing: 0, uncovered: 0 },
    failingInBoth: []
  });
  const defect: Defect = { id: "x", history: "a defect from the history of the project", file: "f", find: "a", replace: "b", expect: { scenario: "files" } };

  it("says caught when the scenario the defect touches changed", () => {
    expect(judgeReplay(comparison({ files: "changed", audit: "same" }), defect)).toMatchObject({ caught: true });
  });

  it("says not caught when that scenario is the same, even if another scenario changed", () => {
    const r = judgeReplay(comparison({ files: "same", audit: "changed" }), defect);
    expect(r.caught).toBe(false);
    expect(r.other).toEqual(["audit"]);
  });

  it("lists the other scenarios that differ, never the one the defect touches, even when that one changed too", () => {
    const r = judgeReplay(comparison({ files: "changed", audit: "changed", changes: "same" }), defect);
    expect(r.caught).toBe(true);
    expect(r.other).toEqual(["audit"]);
  });

  it("says not caught when the scenario is not in the comparison at all", () => {
    expect(judgeReplay(comparison({ audit: "same" }), defect).caught).toBe(false);
  });

  it("says caught for a new or missing scenario too: it is a difference", () => {
    expect(judgeReplay(comparison({ files: "missing" }), defect).caught).toBe(true);
  });
});

describe("prepareFor", () => {
  const defect: Defect = { id: "x", history: "a defect from the history of the project", file: "src/a.css", find: "one", replace: "two", expect: { scenario: "files" } };

  it("changes the candidate's file and leaves the base's alone, so the base stays the clean build to compare against", () => {
    const written: Array<[string, string]> = [];
    const prepare = prepareFor(defect, { read: () => "has one in it", write: (path, text) => void written.push([path, text]) });
    prepare("base", "W/base");
    expect(written).toEqual([]);
    prepare("candidate", "W/candidate");
    expect(written).toEqual([[join("W/candidate", "src/a.css"), "has two in it"]]);
  });
});

describe("replayExitCode", () => {
  it("is 0 only when every defect was caught", () => {
    expect(replayExitCode([{ caught: true }, { caught: true }])).toBe(0);
    expect(replayExitCode([{ caught: true }, { caught: false }])).toBe(1);
    expect(replayExitCode([{ caught: false }])).toBe(1);
  });
});

describe("the recorded replay", () => {
  const path = join(ROOT, "docs", "measurements", "2026-12-15-behavior-replay.json");
  interface ReplayRecord {
    sha: string;
    control: { same: number; changed: number; new: number; missing: number; uncovered: number };
    results: Array<{ id: string; caught: boolean; expectedScenario: string; verdicts: Record<string, string>; otherScenariosThatDiffer: string[]; differences: string[] }>;
  }
  const record = () => JSON.parse(readFileSync(path, "utf8")) as ReplayRecord;

  it("has a result for every defect, with the commit it was run on", () => {
    expect(existsSync(path)).toBe(true);
    expect(record().sha).toMatch(/^[0-9a-f]{7,40}$/);
    expect(record().results.map((r) => r.id).sort()).toEqual(DEFECTS.map((d) => d.id).sort());
  });

  it("carries no path of the machine it was made on", () => {
    expect(readFileSync(path, "utf8")).not.toMatch(/[A-Za-z]:[\\/]+Users[\\/]/);
    expect(readFileSync(path, "utf8")).not.toMatch(/repoRoot/);
  });

  it("names, for each defect, the scenario the defect says it touches", () => {
    for (const r of record().results) expect(r.expectedScenario).toBe(DEFECTS.find((d) => d.id === r.id)!.expect.scenario);
  });

  it("says caught exactly when the scenario it touches was not the same, so the flag and the verdicts cannot disagree", () => {
    for (const r of record().results) {
      expect(r.verdicts[r.expectedScenario]).toBeDefined();
      expect(r.caught).toBe(r.verdicts[r.expectedScenario] !== "same");
    }
  });

  it("lists the other scenarios that differ exactly as the verdicts show them, and says what differed whenever it was caught", () => {
    for (const r of record().results) {
      const others = Object.entries(r.verdicts).filter(([id, v]) => id !== r.expectedScenario && v !== "same").map(([id]) => id).sort();
      expect([...r.otherScenariosThatDiffer].sort()).toEqual(others);
      if (r.caught) expect(r.differences.length).toBeGreaterThan(0);
    }
  });

  // The README says the comparison sees all three. If a later replay does not, this fails until the record and the README
  // both say so.
  it("says the comparison caught every one of the defects", () => {
    for (const r of record().results) expect(r.caught).toBe(true);
  });

  it("says the clean build compared with itself was the same everywhere it has a scenario, and had something to compare", () => {
    const { control } = record();
    expect(control).toMatchObject({ changed: 0, new: 0, missing: 0 });
    expect(control.same).toBeGreaterThan(0);
  });
});
