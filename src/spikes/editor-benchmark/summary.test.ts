import { describe, expect, it } from "vitest";
import { loadedBytes, median, runError, summarizeScenario, type RunRecord } from "./summary.mjs";

// The harness's arithmetic and its verdict on a run, tested on their own, because results.json is
// only as honest as these two functions.
const run = (over: Partial<RunRecord> = {}): RunRecord => ({
  failed: false,
  privateBytes: 100,
  workingSetBytes: 200,
  readyMs: 50,
  loadedBytes: 1000,
  ...over
});

describe("median", () => {
  it("takes the middle of an odd count, the mean of the middle two of an even count, and 0 for none", () => {
    expect(median([3, 1, 2])).toBe(2);
    expect(median([4, 1, 3, 2])).toBe(2.5);
    expect(median([7])).toBe(7);
    expect(median([])).toBe(0);
  });

  it("does not depend on the order it is given and leaves its input alone", () => {
    const input = [9, 1, 5];
    expect(median(input)).toBe(5);
    expect(input).toEqual([9, 1, 5]);
  });
});

describe("runError: what makes a run count as failed", () => {
  const ok = { error: null };
  const rows = (...equal: boolean[]) => equal.map((e, i) => ({ name: `f${i}.ts`, equal: e }));

  it("is a timeout when the page never reported", () => {
    expect(runError({ outcome: null, verified: null, timeoutSeconds: 60 })).toBe("no result within 60 seconds");
  });

  it("is the page's own error when it reported one, even if verification also ran", () => {
    expect(runError({ outcome: { error: "boom" }, verified: rows(true), timeoutSeconds: 60 })).toBe("boom");
  });

  it("is a failure to verify when the page could not compare the editor with the file", () => {
    expect(runError({ outcome: ok, verified: null, timeoutSeconds: 60 })).toBe("the page could not verify what the editor held");
  });

  it("names every file the editor did not hold in full", () => {
    expect(runError({ outcome: ok, verified: rows(true, false, false), timeoutSeconds: 60 })).toBe(
      "the editor did not hold the full text of: f1.ts, f2.ts"
    );
  });

  it("is no error only when the page reported none and every file matched", () => {
    expect(runError({ outcome: ok, verified: rows(true, true), timeoutSeconds: 60 })).toBeNull();
  });
});

describe("summarizeScenario", () => {
  it("takes medians of memory and bytes over every run, and of the ready time over the runs that did not fail", () => {
    const s = summarizeScenario([
      run({ privateBytes: 300, workingSetBytes: 30, readyMs: 10, loadedBytes: 5 }),
      run({ privateBytes: 100, workingSetBytes: 10, readyMs: 20, loadedBytes: 1 }),
      run({ privateBytes: 200, workingSetBytes: 20, readyMs: 999, loadedBytes: 3, failed: true })
    ]);
    expect(s.medianPrivateBytes).toBe(200);
    expect(s.medianWorkingSetBytes).toBe(20);
    expect(s.medianLoadedBytes).toBe(3);
    expect(s.medianOpenMs).toBe(15);
  });

  it("rounds each median to a whole number", () => {
    const s = summarizeScenario([run({ privateBytes: 1 }), run({ privateBytes: 2 })]);
    expect(s.medianPrivateBytes).toBe(2);
  });

  it("counts the failed runs, and the scenario fails only when more than half of its runs did", () => {
    expect(summarizeScenario([run(), run(), run({ failed: true })])).toMatchObject({ failedRuns: 1, failed: false });
    expect(summarizeScenario([run(), run({ failed: true }), run({ failed: true })])).toMatchObject({ failedRuns: 2, failed: true });
    expect(summarizeScenario([run(), run({ failed: true })])).toMatchObject({ failedRuns: 1, failed: false });
    expect(summarizeScenario([run({ failed: true }), run({ failed: true })])).toMatchObject({ failedRuns: 2, failed: true });
  });

  it("keeps every run, in order", () => {
    const runs = [run({ privateBytes: 1 }), run({ privateBytes: 2 })];
    expect(summarizeScenario(runs).runs).toEqual(runs);
  });
});

describe("loadedBytes", () => {
  it("adds up the bytes of every successful response, scenario files excluded", () => {
    expect(
      loadedBytes([
        { path: "/bench-monaco.html", status: 200, bytes: 400 },
        { path: "/assets/monaco-abc.js", status: 200, bytes: 4_000_000 },
        { path: "/assets/ts.worker-def.js", status: 200, bytes: 7_000_000 },
        { path: "/scenario/large-log", status: 200, bytes: 20_971_520 }
      ])
    ).toBe(400 + 4_000_000 + 7_000_000);
  });

  it("does not count a response that was not a success", () => {
    expect(
      loadedBytes([
        { path: "/assets/a.js", status: 200, bytes: 10 },
        { path: "/assets/missing.js", status: 404, bytes: 9 },
        { path: "/forbidden", status: 403, bytes: 9 }
      ])
    ).toBe(10);
  });

  it("is zero when nothing was loaded", () => {
    expect(loadedBytes([])).toBe(0);
  });
});
