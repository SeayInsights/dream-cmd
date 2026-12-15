// The feature inventory is only worth anything if it cannot quietly go stale. This file holds two kinds of test:
// the real inventory against the real source tree (the gate), and the checker against inventories made wrong on
// purpose (proof the gate can fail, and for which reason).
import { readdirSync, readFileSync, statSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";
import {
  checkInventory,
  discoverTargets,
  loadInventory,
  summarize,
  type Inventory,
  type Targets
} from "./inventory.ts";
import { scenarioIds } from "./scenarios/index.ts";

const repoRoot = join(dirname(fileURLToPath(import.meta.url)), "..");
const real = loadInventory(join(repoRoot, "behavior", "inventory.json"));
const targets = discoverTargets(repoRoot);

/** Every .rs file under a folder, found without using the code under test. */
function rustFiles(dir: string): string[] {
  const found: string[] = [];
  for (const name of readdirSync(dir)) {
    const path = join(dir, name);
    if (statSync(path).isDirectory()) found.push(...rustFiles(path));
    else if (name.endsWith(".rs")) found.push(path);
  }
  return found;
}

/** A small inventory that is correct for a small tree, to break one thing at a time. */
const smallTargets: Targets = { commands: ["fs_list", "pty_spawn"], components: ["FileTree"] };
function small(): Inventory {
  return {
    version: 1,
    features: [
      {
        id: "files-open",
        area: "Files",
        covers: ["command:fs_list", "component:FileTree"],
        reached: "Files button, then Open on a folder",
        fixture: "project-basic",
        evidence: ["screenshot", "text"],
        risk: "medium",
        scenario: "files"
      }
    ],
    excluded: [{ target: "command:pty_spawn", reason: "Covered by the terminal scenario in a later phase; no scenario drives a shell yet." }]
  };
}
const ids = ["files", "changes", "audit"];

describe("the real inventory against the real source tree", () => {
  it("has no problem: every Tauri command and every component folder is covered or excluded with a reason", () => {
    expect(checkInventory(real, targets, scenarioIds)).toEqual([]);
  });

  it("finds as many Tauri commands as there are #[tauri::command] attributes in the Rust source, counted separately", () => {
    let attributes = 0;
    for (const file of rustFiles(join(repoRoot, "src-tauri", "src"))) {
      for (const line of readFileSync(file, "utf8").split(/\r?\n/)) {
        if (/^\s*#\[tauri::command/.test(line)) attributes += 1;
      }
    }
    expect(attributes).toBeGreaterThan(30);
    expect(targets.commands.length).toBe(attributes);
  });

  it("finds every folder under src/components and none of the files beside them", () => {
    const folders = readdirSync(join(repoRoot, "src", "components"))
      .filter((name) => statSync(join(repoRoot, "src", "components", name)).isDirectory())
      .sort();
    expect(targets.components).toEqual(folders);
    expect(targets.components).toContain("FileTree");
    expect(targets.components).not.toContain("styles.test.ts");
  });

  it("names the scenarios it points at, and the runner has each of them", () => {
    const named = new Set(real.features.map((f) => f.scenario).filter((s): s is string => s !== null));
    expect(named.size).toBeGreaterThan(0);
    for (const id of named) expect(scenarioIds).toContain(id);
  });
});

describe("the checker, against inventories made wrong on purpose", () => {
  it("accepts the small inventory", () => {
    expect(checkInventory(small(), smallTargets, ids)).toEqual([]);
  });

  it("names a command with no entry and no exclusion", () => {
    const problems = checkInventory(small(), { ...smallTargets, commands: [...smallTargets.commands, "fs_write"] }, ids);
    expect(problems).toEqual(["command:fs_write is in the source but has no feature and no exclusion"]);
  });

  it("names a component folder with no entry and no exclusion", () => {
    const problems = checkInventory(small(), { ...smallTargets, components: ["FileTree", "Sidebar"] }, ids);
    expect(problems).toEqual(["component:Sidebar is in the source but has no feature and no exclusion"]);
  });

  it("names an entry for something that is no longer in the source", () => {
    const inv = small();
    inv.features[0]!.covers.push("command:fs_gone");
    expect(checkInventory(inv, smallTargets, ids)).toEqual(['feature "files-open" covers command:fs_gone, which is not in the source']);
  });

  it("names an exclusion for something that is no longer in the source", () => {
    const inv = small();
    inv.excluded.push({ target: "component:Gone", reason: "A long enough reason to read, but about nothing that exists." });
    expect(checkInventory(inv, smallTargets, ids)).toEqual(["exclusion component:Gone is not in the source"]);
  });

  it("refuses an exclusion with no reason, or a one-word reason", () => {
    const inv = small();
    inv.excluded[0]!.reason = "later";
    expect(checkInventory(inv, smallTargets, ids)).toEqual(["exclusion command:pty_spawn needs a reason of at least 20 characters"]);
    inv.excluded[0]!.reason = "";
    expect(checkInventory(inv, smallTargets, ids)).toEqual(["exclusion command:pty_spawn needs a reason of at least 20 characters"]);
  });

  it("refuses a target that is both covered and excluded", () => {
    const inv = small();
    inv.excluded.push({ target: "command:fs_list", reason: "Excluded by mistake while it is also covered above." });
    expect(checkInventory(inv, smallTargets, ids)).toEqual(["command:fs_list is both covered by a feature and excluded"]);
  });

  it("refuses two features with one id", () => {
    const inv = small();
    inv.features.push({ ...inv.features[0]! });
    expect(checkInventory(inv, smallTargets, ids)).toEqual(['feature id "files-open" is used twice']);
  });

  it("refuses a scenario that the runner does not have, and allows no scenario at all", () => {
    const inv = small();
    inv.features[0]!.scenario = "no-such-scenario";
    expect(checkInventory(inv, smallTargets, ids)).toEqual(['feature "files-open" names scenario "no-such-scenario", which the runner does not have']);
    inv.features[0]!.scenario = null;
    expect(checkInventory(inv, smallTargets, ids)).toEqual([]);
  });

  it("refuses an unknown kind of evidence, an empty list of it, and an unknown risk class", () => {
    const inv = small();
    inv.features[0]!.evidence = ["screenshot", "vibes" as never];
    inv.features[0]!.risk = "scary" as never;
    expect(checkInventory(inv, smallTargets, ids)).toEqual([
      'feature "files-open" asks for evidence "vibes", which the runner cannot capture',
      'feature "files-open" has risk "scary"; it must be low, medium or high'
    ]);
    inv.features[0]!.risk = "low";
    inv.features[0]!.evidence = [];
    expect(checkInventory(inv, smallTargets, ids)).toEqual(['feature "files-open" lists no evidence to capture']);
  });

  it("refuses a feature that covers nothing, and a malformed target", () => {
    const inv = small();
    inv.features.push({ id: "empty", area: "Files", covers: [], reached: "nowhere", fixture: null, evidence: ["text"], risk: "low", scenario: null });
    inv.features[0]!.covers.push("fs_list");
    expect(checkInventory(inv, smallTargets, ids)).toEqual([
      'feature "files-open" covers "fs_list", which is not written command:<name> or component:<name>',
      'feature "empty" covers nothing'
    ]);
  });
});

describe("what the inventory says it does not cover", () => {
  it("counts features with a scenario and lists the ones without, so no claim is wider than the scenarios", () => {
    const inv = small();
    inv.features.push({ id: "pty", area: "Terminal", covers: ["command:pty_spawn"], reached: "Terminal tab", fixture: null, evidence: ["text"], risk: "high", scenario: null });
    inv.excluded = [];
    const summary = summarize(inv, ids);
    expect(summary.features).toBe(2);
    expect(summary.withScenario).toBe(1);
    expect(summary.withoutScenario).toEqual(["pty"]);
    expect(summary.excluded).toBe(0);
  });

  it("is, for the real inventory, an honest count: some features have no scenario yet and say so", () => {
    const summary = summarize(real, scenarioIds);
    expect(summary.withScenario + summary.withoutScenario.length).toBe(summary.features);
    expect(summary.withoutScenario.length).toBeGreaterThan(0);
  });
});
