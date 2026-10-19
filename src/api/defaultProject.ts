import type { DreamProject } from "./types";

// The project to select on load: the dream-command project if present, otherwise the first
// active one, otherwise the first. Returns null when there are none, so the app can show an
// empty state instead of reading a property of undefined.
export function pickDefaultProjectId(projects: DreamProject[]): string | null {
  return (
    projects.find((project) => project.id === "dream-command")?.id ??
    projects.find((project) => project.phase === "active")?.id ??
    projects[0]?.id ??
    null
  );
}
