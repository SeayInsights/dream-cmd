import type { DreamProject } from "./types";

// The project to select on load. Returns null when there are none, so the app can show an
// empty state instead of reading a property of undefined.
export function pickDefaultProjectId(projects: DreamProject[]): string | null {
  return projects.find((project) => project.id === "dream-command")?.id ?? projects[0]?.id ?? null;
}
