// The harness's arithmetic and its verdict on a run, kept apart from run-bench.mjs so summary.test.ts
// can test them. results.json is only as honest as these functions.

export function median(values) {
  const sorted = [...values].sort((a, b) => a - b);
  const mid = Math.floor(sorted.length / 2);
  if (sorted.length === 0) return 0;
  return sorted.length % 2 ? sorted[mid] : (sorted[mid - 1] + sorted[mid]) / 2;
}

// Why a run counts as failed, or null when it does not. A run fails if the page never reported,
// reported an error, could not check what the editor held, or held less than the whole file.
export function runError({ outcome, verified, timeoutSeconds }) {
  if (!outcome) return `no result within ${timeoutSeconds} seconds`;
  if (outcome.error) return outcome.error;
  if (verified === null) return "the page could not verify what the editor held";
  const wrong = verified.filter((row) => !row.equal).map((row) => row.name);
  return wrong.length ? `the editor did not hold the full text of: ${wrong.join(", ")}` : null;
}

// Memory and bytes are medians over every run, because a failed run still used memory; the ready
// time is a median over the runs that did not fail, because a failed run has no ready time. A
// scenario fails when more than half of its runs did.
export function summarizeScenario(runs) {
  const failedRuns = runs.filter((run) => run.failed).length;
  const ok = runs.filter((run) => !run.failed);
  return {
    failed: failedRuns * 2 > runs.length,
    failedRuns,
    runs,
    medianPrivateBytes: Math.round(median(runs.map((run) => run.privateBytes))),
    medianWorkingSetBytes: Math.round(median(runs.map((run) => run.workingSetBytes))),
    medianOpenMs: Math.round(median(ok.map((run) => run.readyMs))),
    medianLoadedBytes: Math.round(median(runs.map((run) => run.loadedBytes)))
  };
}

// Bytes the page loaded: every successful response the local server logged, except the scenario
// files themselves, which are the test input and not part of what the editor costs to load.
export function loadedBytes(log) {
  return log.filter((entry) => entry.status === 200 && !entry.path.startsWith("/scenario/")).reduce((sum, entry) => sum + entry.bytes, 0);
}
