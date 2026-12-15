// The evidence recorder. A scenario hands it what it saw; it writes each piece under the scenario's folder, hashes the
// bytes that were written, and at the end writes run.json. Two runs that saw the same thing must write the same bytes,
// so structured evidence is written with sorted keys and text is masked for what legitimately differs between runs.
import { createHash } from "node:crypto";
import { mkdirSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { EVIDENCE_KINDS, type Evidence } from "../inventory.ts";

export type Mask = [pattern: string | RegExp, replacement: string];

export interface EvidenceEntry {
  scenario: string;
  name: string;
  kind: Evidence;
  /** Path under the run folder, with forward slashes. */
  file: string;
  bytes: number;
  sha256: string;
}

export interface CheckResult {
  scenario: string;
  name: string;
  ok: boolean;
  detail: string;
}

export interface RunMeta {
  /** `sha` is the commit the build was made from, when the caller knows it; `exeSha256` is the build's own hash. */
  build: { sha: string | null; identifier: string; exeSha256?: string };
  scenarios: string[];
  /** What differs between runs of the same build and is left out of the stable digest. */
  volatile: { startedAt: string; finishedAt: string; outDir: string; exe: string };
}

export interface Run extends RunMeta {
  schema: 1;
  entries: EvidenceEntry[];
  checks: CheckResult[];
}

export interface Recorder {
  record(scenario: string, name: string, kind: Evidence, data: string | Uint8Array | unknown): EvidenceEntry;
  check(scenario: string, name: string, ok: boolean, detail?: string): CheckResult;
  entries(): EvidenceEntry[];
  checks(): CheckResult[];
  failed(): CheckResult[];
  finish(meta: RunMeta): Run;
}

const EXTENSION: Record<Evidence, string> = {
  screenshot: "png",
  text: "txt",
  a11y: "json",
  console: "json",
  calls: "json",
  memory: "json",
  datadir: "json"
};
const SAFE = /^[A-Za-z0-9][A-Za-z0-9._-]{0,79}$/;

function sortKeys(value: unknown): unknown {
  if (Array.isArray(value)) return value.map(sortKeys);
  if (value !== null && typeof value === "object") {
    return Object.fromEntries(
      Object.entries(value as Record<string, unknown>)
        .sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))
        .map(([key, inner]) => [key, sortKeys(inner)])
    );
  }
  return value;
}

/** JSON with every object's keys sorted, two-space indented, ending in a newline. */
export function stableJson(value: unknown): string {
  return `${JSON.stringify(sortKeys(value), null, 2)}\n`;
}

function applyMasks(text: string, masks: Mask[]): string {
  let out = text;
  for (const [pattern, replacement] of masks) {
    if (typeof pattern === "string") {
      out = out.split(pattern).join(replacement);
    } else {
      const flags = pattern.flags.includes("g") ? pattern.flags : `${pattern.flags}g`;
      out = out.replace(new RegExp(pattern.source, flags), replacement);
    }
  }
  return out;
}

/**
 * A digest of everything in a run that must come out the same every time: what was seen and what was checked. Left out:
 * `volatile` (when and where it ran) and memory evidence, which is a measurement with a spread, not something two runs
 * reproduce byte for byte. Memory is compared against a budget by tolerance, never by hash.
 */
export function stableDigest(run: Run): string {
  const { volatile: _volatile, ...stable } = run;
  const reproduced = { ...stable, entries: stable.entries.filter((e) => e.kind !== "memory") };
  return createHash("sha256").update(stableJson(reproduced)).digest("hex");
}

export function createRecorder(dir: string, masks: Mask[] = []): Recorder {
  const entries: EvidenceEntry[] = [];
  const checks: CheckResult[] = [];
  const names = new Set<string>();

  return {
    record(scenario, name, kind, data) {
      if (!SAFE.test(scenario)) throw new Error(`"${scenario}" is not a safe scenario id`);
      if (!SAFE.test(name)) throw new Error(`"${name}" is not a safe evidence name`);
      if (!(EVIDENCE_KINDS as readonly string[]).includes(kind)) throw new Error(`"${kind}" is not a kind of evidence`);
      const key = `${scenario}/${name}`;
      if (names.has(key)) throw new Error(`"${key}" was already recorded`);
      names.add(key);

      let bytes: Buffer;
      if (kind === "screenshot") {
        bytes = Buffer.from(data as Uint8Array);
      } else {
        const text = typeof data === "string" ? data : kind === "text" ? String(data) : stableJson(data);
        bytes = Buffer.from(applyMasks(text, masks), "utf8");
      }
      const file = `${scenario}/${name}.${EXTENSION[kind]}`;
      const path = join(dir, scenario, `${name}.${EXTENSION[kind]}`);
      mkdirSync(dirname(path), { recursive: true });
      writeFileSync(path, bytes);
      const entry: EvidenceEntry = { scenario, name, kind, file, bytes: bytes.length, sha256: createHash("sha256").update(bytes).digest("hex") };
      entries.push(entry);
      return entry;
    },
    check(scenario, name, ok, detail = "") {
      const result = { scenario, name, ok, detail };
      checks.push(result);
      return result;
    },
    entries: () => [...entries],
    checks: () => [...checks],
    failed: () => checks.filter((c) => !c.ok),
    finish(meta) {
      const byKey = (a: { scenario: string; name: string }, b: { scenario: string; name: string }) =>
        a.scenario === b.scenario ? (a.name < b.name ? -1 : a.name > b.name ? 1 : 0) : a.scenario < b.scenario ? -1 : 1;
      const run: Run = { schema: 1, ...meta, entries: [...entries].sort(byKey), checks: [...checks] };
      mkdirSync(dir, { recursive: true });
      writeFileSync(join(dir, "run.json"), stableJson(run));
      return run;
    }
  };
}
