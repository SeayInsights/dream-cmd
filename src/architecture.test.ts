import { readdirSync, readFileSync } from "node:fs";
import { dirname, join, relative, sep } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

// The direction imports may go, kept by a test because this repo has no linter. See the milestone "Dream Command's controls come from one shared component layer".
//   src/ui is the bottom layer: it imports nothing else in src.
//   a feature folder (src/components/<Feature>) never imports App.tsx or main.tsx.
//   a feature importing another feature is allowed only for the edges listed below. They are today's, so the list is a ratchet:
//   a new edge fails, and an edge that has gone must be taken off the list. Move shared types down into src/api or src/ui instead of adding one.

const src = join(dirname(fileURLToPath(import.meta.url)));
const SKIP = new Set(["spikes", "fixtures", "__snapshots__"]);

function sources(directory: string): string[] {
  return readdirSync(directory, { withFileTypes: true }).flatMap((entry) => {
    const path = join(directory, entry.name);
    if (entry.isDirectory()) return SKIP.has(entry.name) ? [] : sources(path);
    return /\.(ts|tsx)$/.test(entry.name) && !/\.test\.tsx?$/.test(entry.name) ? [path] : [];
  });
}
const importsOf = (file: string) => [...readFileSync(file, "utf8").matchAll(/(?:from|import)\s*["'](\.[^"']+)["']/g)].map((match) => join(dirname(file), match[1]!));
const parts = (path: string) => relative(src, path).split(sep);
const featureOf = (path: string) => { const p = parts(path); return p[0] === "components" && p.length > 2 ? p[1]! : null; };

/** Feature to feature imports that exist today. */
const ALLOWED_EDGES: readonly string[] = [
  "AccountDialog -> AgentsPanel",
  "AccountDialog -> SessionsPanel",
  "AgentsPanel -> AccountDialog",
  "AgentsPanel -> SessionsPanel",
  "AgentsPanel -> Wizard",
  "Board -> AgentsPanel",
  "Board -> SessionsPanel",
  "Board -> TasksPanel",
  "ConnectionsPanel -> AccountDialog",
  "ConnectionsPanel -> AgentsPanel",
  "ConnectionsPanel -> SessionsPanel",
  "ConnectionsPanel -> Wizard",
  "MapPanel -> SessionsPanel",
  "OnboardingDialog -> AccountDialog",
  "OnboardingDialog -> AgentsPanel",
  "ReviewPanel -> GitPanel",
  "SessionsPanel -> AgentsPanel",
  "SessionsPanel -> GitPanel",
  "SessionsPanel -> TasksPanel",
  "TasksPanel -> SessionsPanel",
  "TemplatesPanel -> AgentsPanel",
  "TopBar -> AccountDialog",
  "TopBar -> AgentsPanel",
  "TopBar -> SessionsPanel",
  "TopBar -> TasksPanel",
  "WorkflowsPanel -> AgentsPanel",
  "WorkflowsPanel -> Wizard",
  "WorkflowsPanel -> SessionsPanel",
  "WorkspacePanel -> Terminal"
];

describe("which way imports go", () => {
  const files = sources(src);

  it("src/ui imports nothing else in src, so every panel can use it and it can use no panel", () => {
    const leaks = files.filter((file) => parts(file)[0] === "ui").flatMap((file) => importsOf(file).filter((target) => parts(target)[0] !== "ui").map((target) => `${relative(src, file)} -> ${relative(src, target)}`));
    expect(leaks).toEqual([]);
  });

  it("no feature folder imports the app's entry files", () => {
    const leaks = files.filter((file) => featureOf(file) !== null).flatMap((file) => importsOf(file).filter((target) => /^(App|main)$/.test(parts(target)[0]!.replace(/\.tsx?$/, ""))).map((target) => `${relative(src, file)} -> ${relative(src, target)}`));
    expect(leaks).toEqual([]);
  });

  it("features import each other only along the edges listed here, and the list holds no edge that is gone", () => {
    const found = new Set<string>();
    for (const file of files) {
      const from = featureOf(file);
      if (!from) continue;
      for (const target of importsOf(file)) {
        const to = featureOf(target);
        if (to && to !== from) found.add(`${from} -> ${to}`);
      }
    }
    expect([...found].filter((edge) => !ALLOWED_EDGES.includes(edge)), "new feature-to-feature imports (move the shared piece down instead)").toEqual([]);
    expect(ALLOWED_EDGES.filter((edge) => !found.has(edge)), "edges that no longer exist (delete them from the list)").toEqual([]);
  });
});
