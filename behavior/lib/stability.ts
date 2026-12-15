// Runs of one build, compared with each other. Phase 1's question is "does this harness give the same answer twice?":
// if it does not, a difference between two builds in Phase 2 cannot be told from noise.
import { stableDigest, type Run } from "./evidence.ts";

export interface Unstable {
  scenario: string;
  name: string;
  kind: "evidence" | "check" | "presence";
  detail: string;
}

export interface Stability {
  runs: number;
  /** Pieces of reproducible evidence plus checks that were compared (memory is not among them). */
  items: number;
  unstable: Unstable[];
  /** Checks that failed in every run: the app or the scenario is wrong, which is not the same as flaky. */
  failing: string[];
  /** Whether every run has the same stable digest. */
  digestsAgree: boolean;
}

const byKey = (a: { scenario: string; name: string }, b: { scenario: string; name: string }) =>
  a.scenario === b.scenario ? (a.name < b.name ? -1 : a.name > b.name ? 1 : 0) : a.scenario < b.scenario ? -1 : 1;

export function compareRuns(runs: Run[]): Stability {
  if (runs.length === 0) throw new Error("no runs to compare");
  const total = runs.length;
  const unstable: Unstable[] = [];
  const failing: string[] = [];

  const evidence = new Map<string, { scenario: string; name: string; hashes: string[] }>();
  const checks = new Map<string, { scenario: string; name: string; passed: number; seen: number }>();
  for (const run of runs) {
    for (const e of run.entries) {
      if (e.kind === "memory") continue;
      const key = `${e.scenario}/${e.name}`;
      const slot = evidence.get(key) ?? { scenario: e.scenario, name: e.name, hashes: [] };
      slot.hashes.push(e.sha256);
      evidence.set(key, slot);
    }
    for (const c of run.checks) {
      const key = `${c.scenario}/${c.name}`;
      const slot = checks.get(key) ?? { scenario: c.scenario, name: c.name, passed: 0, seen: 0 };
      slot.seen += 1;
      if (c.ok) slot.passed += 1;
      checks.set(key, slot);
    }
  }

  for (const slot of [...evidence.values()].sort(byKey)) {
    if (slot.hashes.length < total) {
      unstable.push({ scenario: slot.scenario, name: slot.name, kind: "presence", detail: `recorded in ${slot.hashes.length} of ${total} runs` });
    } else {
      const versions = new Set(slot.hashes).size;
      if (versions > 1) unstable.push({ scenario: slot.scenario, name: slot.name, kind: "evidence", detail: `${versions} different versions in ${total} runs` });
    }
  }
  for (const slot of [...checks.values()].sort(byKey)) {
    if (slot.seen < total) {
      unstable.push({ scenario: slot.scenario, name: slot.name, kind: "presence", detail: `recorded in ${slot.seen} of ${total} runs` });
    } else if (slot.passed === 0) {
      failing.push(`${slot.scenario}: ${slot.name}`);
    } else if (slot.passed < total) {
      unstable.push({ scenario: slot.scenario, name: slot.name, kind: "check", detail: `passed in ${slot.passed} of ${total} runs` });
    }
  }

  const digests = new Set(runs.map(stableDigest));
  return { runs: total, items: evidence.size + checks.size, unstable, failing, digestsAgree: digests.size === 1 };
}
