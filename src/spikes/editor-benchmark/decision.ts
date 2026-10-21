// The decision rule for ADR 0003. It was written before anything was measured and is shared by the
// benchmark script, which records the winner, and by the test, which re-derives it.
//
// 1. An editor that fails a scenario loses that scenario.
// 2. Of the deciding scenarios (tabs and the two large files), the editor with the lower median
//    memory in more of them wins. An equal number of wins, which needs a scenario both editors
//    failed, goes to CodeMirror 6 as in rule 3. (This sentence was added on 2026-10-21 after the
//    measurements, when a test showed the rule was silent; the measured data never reached it.)
// 3. If, in every deciding scenario, the two editors are within 10% of each other, memory does not
//    decide and CodeMirror 6 is chosen for its smaller, modular bundle.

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
  let largestMargin = 0;
  for (const name of deciding) {
    const cm = results.editors.codemirror.scenarios[name];
    const mo = results.editors.monaco.scenarios[name];
    if (cm.failed && mo.failed) continue;
    if (cm.failed || mo.failed) {
      wins[cm.failed ? "monaco" : "codemirror"] += 1;
      largestMargin = 1;
      continue;
    }
    wins[cm.medianPrivateBytes <= mo.medianPrivateBytes ? "codemirror" : "monaco"] += 1;
    const lo = Math.min(cm.medianPrivateBytes, mo.medianPrivateBytes);
    const hi = Math.max(cm.medianPrivateBytes, mo.medianPrivateBytes);
    largestMargin = Math.max(largestMargin, (hi - lo) / hi);
  }
  if (largestMargin < 0.1) return "codemirror";
  return wins.codemirror >= wins.monaco ? "codemirror" : "monaco";
}
