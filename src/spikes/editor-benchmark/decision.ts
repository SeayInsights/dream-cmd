// The decision rule for ADR 0003. It was written before anything was measured and is shared by the
// benchmark script, which records the winner, and by the test, which re-derives it.
//
// 1. An editor that fails a scenario loses that scenario.
// 2. Of the deciding scenarios (tabs and the two large files), the editor with the lower median
//    memory in more of them wins. An equal number of wins, which needs a scenario both editors
//    failed, goes to CodeMirror 6 as in rule 3. (This sentence was added on 2026-10-21 after the
//    measurements, when a test showed the rule was silent; the measured data never reached it.)
// 3. If, in every deciding scenario, the two editors are within 10% of each other, memory does not
//    decide and CodeMirror 6 is chosen for its smaller, modular bundle. The gap is taken as a share
//    of the higher figure, and a gap of exactly 10% counts as within. (This sentence was added on
//    2026-10-21, after the measurements, when review showed the rule was silent on the boundary;
//    every measured gap was 17% or more.)

export type Editor = "codemirror" | "monaco";
export const editors: Editor[] = ["codemirror", "monaco"];
export const scenarios = ["idle", "tabs", "large-json", "large-log"] as const;
export const deciding = ["tabs", "large-json", "large-log"] as const;

export interface ScenarioResult {
  failed: boolean;
  runs: unknown[];
  medianPrivateBytes: number;
  medianOpenMs: number;
}

export interface EditorResults {
  bundleBytes: number;
  scenarios: Record<string, ScenarioResult>;
}

export function decide(results: { editors: Record<Editor, EditorResults> }): Editor {
  const wins: Record<Editor, number> = { codemirror: 0, monaco: 0 };
  let someGapBeyondTenPercent = false;
  for (const name of deciding) {
    const cm = results.editors.codemirror.scenarios[name];
    const mo = results.editors.monaco.scenarios[name];
    if (cm.failed && mo.failed) continue;
    if (cm.failed || mo.failed) {
      wins[cm.failed ? "monaco" : "codemirror"] += 1;
      someGapBeyondTenPercent = true;
      continue;
    }
    wins[cm.medianPrivateBytes <= mo.medianPrivateBytes ? "codemirror" : "monaco"] += 1;
    const lo = Math.min(cm.medianPrivateBytes, mo.medianPrivateBytes);
    const hi = Math.max(cm.medianPrivateBytes, mo.medianPrivateBytes);
    // Integer arithmetic, so a gap of exactly 10% is not decided by rounding: gap/hi > 10%.
    if ((hi - lo) * 10 > hi) someGapBeyondTenPercent = true;
  }
  if (!someGapBeyondTenPercent) return "codemirror";
  return wins.codemirror >= wins.monaco ? "codemirror" : "monaco";
}
