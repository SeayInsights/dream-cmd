// The feature inventory: what Dream Command can do, in a form a test can hold against the source tree.
//
// A target is something the source defines: a Tauri command (`command:fs_list`) or a component folder
// (`component:FileTree`). Every target must be covered by a feature or excluded with a reason, so a command or panel
// added later fails the check until someone says what it is and how it is exercised. That is the whole point of the
// file: a claim of "nothing else broke" is only as wide as this list, and the list cannot be allowed to go stale.
import { readdirSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";

/** What a scenario can capture. The runner implements each of these. */
export const EVIDENCE_KINDS = ["screenshot", "text", "a11y", "console", "calls", "memory", "datadir"] as const;
export type Evidence = (typeof EVIDENCE_KINDS)[number];

export const RISK_CLASSES = ["low", "medium", "high"] as const;
export type Risk = (typeof RISK_CLASSES)[number];

export interface Feature {
  id: string;
  area: string;
  /** Targets this feature exercises, each written `command:<name>` or `component:<name>`. */
  covers: string[];
  /** How a person reaches it, in words. */
  reached: string;
  /** The fixture it needs (see behavior/lib/fixture.ts), or null when it needs none. */
  fixture: string | null;
  evidence: Evidence[];
  risk: Risk;
  /** The scenario that drives it, or null when no scenario does yet. Null is allowed and is counted as uncovered. */
  scenario: string | null;
}

export interface Exclusion {
  target: string;
  reason: string;
}

export interface Inventory {
  version: 1;
  features: Feature[];
  excluded: Exclusion[];
}

export interface Targets {
  commands: string[];
  components: string[];
}

const TARGET = /^(command|component):[A-Za-z0-9_]+$/;
const MIN_REASON = 20;

function walk(dir: string, suffix: string): string[] {
  const found: string[] = [];
  for (const name of readdirSync(dir)) {
    const path = join(dir, name);
    if (statSync(path).isDirectory()) found.push(...walk(path, suffix));
    else if (name.endsWith(suffix)) found.push(path);
  }
  return found;
}

/** The Tauri commands and component folders in the source tree under `repoRoot`. */
export function discoverTargets(repoRoot: string): Targets {
  const commands = new Set<string>();
  // An attribute at the start of a line, then anything that may sit between it and the function (other attributes,
  // doc comments), then the function name. A mention inside a comment does not start a line with the attribute.
  const attribute = /^[ \t]*#\[tauri::command[^\]]*\]((?:\s|\/\/[^\n]*\n|#\[[^\]]*\])*?)(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?fn\s+(\w+)/gm;
  for (const file of walk(join(repoRoot, "src-tauri", "src"), ".rs")) {
    const text = readFileSync(file, "utf8");
    for (const match of text.matchAll(attribute)) commands.add(match[2]!);
  }
  const componentsDir = join(repoRoot, "src", "components");
  const components = readdirSync(componentsDir)
    .filter((name) => statSync(join(componentsDir, name)).isDirectory())
    .sort();
  return { commands: [...commands].sort(), components };
}

export function loadInventory(path: string): Inventory {
  const parsed: unknown = JSON.parse(readFileSync(path, "utf8"));
  if (typeof parsed !== "object" || parsed === null) throw new Error(`${path} is not an object`);
  const inv = parsed as Partial<Inventory>;
  if (inv.version !== 1) throw new Error(`${path}: version must be 1`);
  if (!Array.isArray(inv.features) || !Array.isArray(inv.excluded)) throw new Error(`${path}: features and excluded must be lists`);
  return inv as Inventory;
}

/** Every problem the inventory has against the source. An empty list means it holds. */
export function checkInventory(inv: Inventory, targets: Targets, scenarioIds: readonly string[]): string[] {
  const problems: string[] = [];
  const known = new Set([...targets.commands.map((c) => `command:${c}`), ...targets.components.map((c) => `component:${c}`)]);
  const covered = new Set<string>();
  const seen = new Set<string>();

  for (const feature of inv.features) {
    if (seen.has(feature.id)) problems.push(`feature id "${feature.id}" is used twice`);
    seen.add(feature.id);

    for (const target of feature.covers) {
      if (!TARGET.test(target)) {
        problems.push(`feature "${feature.id}" covers "${target}", which is not written command:<name> or component:<name>`);
      } else if (!known.has(target)) {
        problems.push(`feature "${feature.id}" covers ${target}, which is not in the source`);
      } else {
        covered.add(target);
      }
    }
    if (feature.covers.length === 0) problems.push(`feature "${feature.id}" covers nothing`);

    if (feature.evidence.length === 0) problems.push(`feature "${feature.id}" lists no evidence to capture`);
    for (const kind of feature.evidence) {
      if (!(EVIDENCE_KINDS as readonly string[]).includes(kind)) {
        problems.push(`feature "${feature.id}" asks for evidence "${kind}", which the runner cannot capture`);
      }
    }
    if (!(RISK_CLASSES as readonly string[]).includes(feature.risk)) {
      problems.push(`feature "${feature.id}" has risk "${feature.risk}"; it must be low, medium or high`);
    }
    if (feature.scenario !== null && !scenarioIds.includes(feature.scenario)) {
      problems.push(`feature "${feature.id}" names scenario "${feature.scenario}", which the runner does not have`);
    }
  }

  const excluded = new Set<string>();
  for (const exclusion of inv.excluded) {
    if (!known.has(exclusion.target)) problems.push(`exclusion ${exclusion.target} is not in the source`);
    if (exclusion.reason.trim().length < MIN_REASON) {
      problems.push(`exclusion ${exclusion.target} needs a reason of at least ${MIN_REASON} characters`);
    }
    excluded.add(exclusion.target);
  }
  for (const target of excluded) {
    if (covered.has(target)) problems.push(`${target} is both covered by a feature and excluded`);
  }

  for (const target of known) {
    if (!covered.has(target) && !excluded.has(target)) {
      problems.push(`${target} is in the source but has no feature and no exclusion`);
    }
  }
  return problems;
}

export interface Summary {
  features: number;
  withScenario: number;
  /** Ids of the features no scenario drives. A report must name these, so no claim is wider than the scenarios. */
  withoutScenario: string[];
  excluded: number;
}

export function summarize(inv: Inventory, scenarioIds: readonly string[]): Summary {
  const driven = inv.features.filter((f) => f.scenario !== null && scenarioIds.includes(f.scenario));
  const undriven = inv.features.filter((f) => !driven.includes(f));
  return { features: inv.features.length, withScenario: driven.length, withoutScenario: undriven.map((f) => f.id), excluded: inv.excluded.length };
}
