import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { compareToBudget, summarizeSamples } from "./memoryMeasure";

// Holds ADR 0002's measured figures to the committed record they come from (docs/measurements/2026-10-30-memory.json,
// written from the raw runs by the work order's evidence), recomputing every number from the raw samples. It cannot say
// the measurement was done honestly; it says the ADR and the record agree, and that the verdict follows from the samples.
const read = (relative: string) => readFileSync(new URL(relative, import.meta.url), "utf8");
const adr = read("../../docs/adr/0002-tauri-rust-shell.md");

interface State {
  state: string;
  processes: number;
  privateWorkingSetBytes: number[];
  workingSetBytesLastSample: number;
  privateBytesLastSample: number;
  byRoleLastSample: Record<string, { count: number; privateWorkingSet: number }>;
  incomplete: number[];
  strays: number;
}
interface MeasurementRecord {
  budgetMiB: number;
  metric: string;
  runs: Array<{ run: number; states: State[] }>;
}
const record = JSON.parse(read("../../docs/measurements/2026-10-30-memory.json")) as MeasurementRecord;
const MIB = 1024 * 1024;
const one = (n: number) => n.toFixed(1);
const median = (s: State) => summarizeSamples(s.privateWorkingSetBytes).median / MIB;

describe("the memory measurement record", () => {
  it("has the same states, in the same order, in every run, each with samples", () => {
    const names = record.runs.map((r) => r.states.map((s) => s.state));
    expect(names.length).toBeGreaterThanOrEqual(2);
    for (const run of names) expect(run).toEqual(names[0]);
    for (const run of record.runs) for (const s of run.states) expect(s.privateWorkingSetBytes.length).toBeGreaterThanOrEqual(3);
  });

  it("counts each state's processes the same two ways, and lists none without a figure and none stray", () => {
    for (const run of record.runs) {
      for (const s of run.states) {
        const byRole = Object.values(s.byRoleLastSample).reduce((sum, r) => sum + r.count, 0);
        expect(byRole, `${s.state} run ${run.run}`).toBe(s.processes);
        expect(s.incomplete).toEqual([]);
        expect(s.strays).toBe(0);
      }
    }
  });

  it("measures the budget the ADR's Decision states", () => {
    expect(record.budgetMiB).toBe(600);
    expect(adr).toMatch(/under about 600 MB across all processes/);
    expect(record.metric).toMatch(/private working set/i);
  });
});

describe("ADR 0002's measurement", () => {
  const first = record.runs[0].states;
  const second = record.runs[1].states;

  it("has a row for every measured state with the process count and each run's median, as the record gives them", () => {
    for (let i = 0; i < first.length; i++) {
      const row = new RegExp(`\\|\\s*${first[i].state}\\s*\\|\\s*${first[i].processes}\\s*\\|\\s*${one(median(first[i]))}\\s*\\|\\s*${one(median(second[i]))}\\s*\\|`);
      expect(adr, `row for ${first[i].state}`).toMatch(row);
    }
  });

  it("gives the range of the summed working set and of the private bytes it also measured, so the choice of metric is visible", () => {
    for (let i = 0; i < first.length; i++) {
      const ws = [first[i].workingSetBytesLastSample, second[i].workingSetBytesLastSample].map((n) => n / MIB).sort((a, b) => a - b);
      const pb = [first[i].privateBytesLastSample, second[i].privateBytesLastSample].map((n) => n / MIB).sort((a, b) => a - b);
      expect(adr).toContain(`${one(ws[0])} to ${one(ws[1])}`);
      expect(adr).toContain(`${one(pb[0])} to ${one(pb[1])}`);
    }
  });

  it("says under the target in every state if, and only if, every median in the record is under it", () => {
    const all = [...first, ...second].map((s) => compareToBudget(summarizeSamples(s.privateWorkingSetBytes).median, record.budgetMiB).within);
    const sentence = /under the 600 MiB target in every measured state/;
    expect(sentence.test(adr)).toBe(all.every(Boolean));
    if (!all.every(Boolean)) expect(adr).toMatch(/over the 600 MiB target/);
  });

  it("names the largest median and the margin to the target, as the record gives them", () => {
    const largest = Math.max(...[...first, ...second].map(median));
    expect(adr).toContain(`${one(largest)} MiB`);
    expect(adr).toContain(`${one(record.budgetMiB - largest)} MiB`);
  });

  it("states what the measurement does not cover", () => {
    for (const limit of [/one machine/i, /this repository/i, /no agents/i, /not a large/i]) expect(adr).toMatch(limit);
  });
});
