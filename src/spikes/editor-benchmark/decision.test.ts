import { describe, expect, it } from "vitest";
import { decide, type Editor, type EditorResults, type ScenarioResult } from "./decision";

// Builds results for both editors. Memory is given in MB for tabs, large-json and large-log; the
// idle scenario is filled so that it points the opposite way, to prove it never decides.
function scenario(mb: number, failed = false): ScenarioResult {
  return { failed, runs: [], medianPrivateBytes: mb * 1048576, medianOpenMs: 100 };
}

function editor(mb: [number, number, number], failed: [boolean, boolean, boolean] = [false, false, false], idleMb = 100): EditorResults {
  return {
    bundleBytes: 0,
    scenarios: {
      idle: scenario(idleMb),
      tabs: scenario(mb[0], failed[0]),
      "large-json": scenario(mb[1], failed[1]),
      "large-log": scenario(mb[2], failed[2])
    }
  };
}

const run = (cm: EditorResults, mo: EditorResults): Editor => decide({ editors: { codemirror: cm, monaco: mo } });

describe("the ADR 0003 decision rule", () => {
  it("rule 2: the editor with lower memory in more of the deciding scenarios wins, by a clear margin", () => {
    expect(run(editor([100, 100, 100]), editor([200, 200, 200]))).toBe("codemirror");
    expect(run(editor([200, 200, 200]), editor([100, 100, 100]))).toBe("monaco");
  });

  it("rule 2: a majority of the three scenarios decides, in either direction", () => {
    expect(run(editor([100, 100, 200]), editor([200, 200, 100]))).toBe("codemirror");
    expect(run(editor([200, 200, 100]), editor([100, 100, 200]))).toBe("monaco");
    expect(run(editor([100, 200, 200]), editor([200, 100, 100]))).toBe("monaco");
  });

  it("rule 3: when every deciding scenario is within 10%, memory does not decide and CodeMirror is chosen, even if Monaco is lower in all three", () => {
    expect(run(editor([100, 100, 100]), editor([92, 92, 92]))).toBe("codemirror");
    expect(run(editor([100, 100, 100]), editor([91, 95, 99]))).toBe("codemirror");
  });

  it("rule 3: one scenario clearly past 10% is enough to leave the tie-break", () => {
    expect(run(editor([100, 100, 100]), editor([89, 99, 99]))).toBe("monaco");
    expect(run(editor([89, 99, 99]), editor([100, 100, 100]))).toBe("codemirror");
  });

  it("rule 1: an editor that fails a scenario loses it, whatever it measured", () => {
    // CodeMirror measures lower everywhere but failed two scenarios: Monaco wins those two.
    expect(run(editor([100, 100, 100], [true, true, false]), editor([150, 150, 150]))).toBe("monaco");
    // Monaco failed one scenario and is clearly lower in the other two: two wins to one.
    expect(run(editor([200, 200, 200]), editor([100, 100, 100], [true, false, false]))).toBe("monaco");
    // Monaco failed two scenarios and is clearly lower in the third: one win to two.
    expect(run(editor([200, 200, 200]), editor([100, 100, 100], [true, true, false]))).toBe("codemirror");
  });

  it("rule 1: a scenario both editors fail counts for neither", () => {
    expect(run(editor([100, 100, 100], [true, false, false]), editor([100, 100, 100], [true, false, false]))).toBe("codemirror");
    // Tabs is skipped; Monaco is clearly lower in the other two.
    expect(run(editor([200, 200, 200], [true, false, false]), editor([100, 100, 100], [true, false, false]))).toBe("monaco");
  });

  it("an equal number of wins goes to CodeMirror, as in rule 3 (the written rule is silent; this can only happen when a scenario is skipped)", () => {
    // Tabs is skipped. Monaco is clearly lower in large-json, CodeMirror in large-log: one win each.
    expect(run(editor([200, 200, 100], [true, false, false]), editor([100, 100, 200], [true, false, false]))).toBe("codemirror");
  });

  it("the idle scenario never decides", () => {
    expect(run(editor([100, 100, 100], [false, false, false], 900), editor([200, 200, 200], [false, false, false], 100))).toBe("codemirror");
    expect(run(editor([200, 200, 200], [false, false, false], 100), editor([100, 100, 100], [false, false, false], 900))).toBe("monaco");
  });
});
