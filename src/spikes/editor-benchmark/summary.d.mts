export interface RunRecord {
  failed: boolean;
  privateBytes: number;
  workingSetBytes: number;
  readyMs: number | null;
  loadedBytes: number;
}
export interface ScenarioSummary {
  failed: boolean;
  failedRuns: number;
  runs: RunRecord[];
  medianPrivateBytes: number;
  medianWorkingSetBytes: number;
  medianOpenMs: number;
  medianLoadedBytes: number;
}
export interface VerifyRow {
  name: string;
  equal: boolean;
}
export function median(values: number[]): number;
export function runError(input: {
  outcome: { error: string | null } | null;
  verified: VerifyRow[] | null;
  timeoutSeconds: number;
}): string | null;
export function summarizeScenario(runs: RunRecord[]): ScenarioSummary;
export function loadedBytes(log: { path: string; status: number; bytes: number }[]): number;
