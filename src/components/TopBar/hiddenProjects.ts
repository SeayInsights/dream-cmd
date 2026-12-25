export interface HiddenProject {
  id: string;
  name: string;
}

const KEY = "dream-command.hidden-projects.v1";

export function readHiddenProjects(): HiddenProject[] {
  try {
    const parsed = JSON.parse(window.localStorage.getItem(KEY) ?? "[]") as unknown;
    if (!Array.isArray(parsed)) return [];
    return parsed.filter((item): item is HiddenProject => !!item && typeof item === "object" && typeof (item as HiddenProject).id === "string" && typeof (item as HiddenProject).name === "string");
  } catch {
    return [];
  }
}

export function writeHiddenProjects(projects: HiddenProject[]): void {
  window.localStorage.setItem(KEY, JSON.stringify(projects));
}
