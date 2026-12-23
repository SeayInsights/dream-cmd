import type { DreamProject } from "./types";

// The project to select on load: the first active one, otherwise the first. Returns null when
// there are none, so the app can show an empty state instead of reading a property of undefined.
export function pickDefaultProjectId(projects: DreamProject[]): string | null {
  return projects.find((project) => project.phase === "active")?.id ?? projects[0]?.id ?? null;
}

// The saved folder is a window preference. Match it to the registered project rather than
// persisting a second project ID that could disagree with Dream Studio's project list.
export function projectForFolder(projects: DreamProject[], folder: string): DreamProject | null {
  const normalized = (path: string) => {
    const slashes = path.trim().replace(/\\/g, "/").replace(/\/+$/, "");
    return /^[a-z]:\//i.test(slashes) || slashes.startsWith("//") ? slashes.toLowerCase() : slashes;
  };
  const target = normalized(folder);
  return target ? projects.find((project) => project.path?.trim() && normalized(project.path) === target) ?? null : null;
}
