import type { PanelId } from "../components/TopBar";
import type { AvailableWorkspaceMode } from "../components/WorkspaceModes";

export const SHELL_WIDTH_KEYS = {
  project: "dream-command.project-rail-width",
  rail: "dream-command.right-rail-width",
  panel: "dream-command.detail-panel-width"
} as const;
export const PROJECT_RAIL_EXPANDED_KEY = "dream-command.project-rail-expanded";

export function readProjectRailExpanded(): boolean {
  try {
    return window.localStorage.getItem(PROJECT_RAIL_EXPANDED_KEY) === "true";
  } catch {
    return false;
  }
}

export function readShellWidth(key: string, fallback: number): number {
  try {
    const stored = Number(window.localStorage.getItem(key));
    return Number.isFinite(stored) && stored > 0 ? stored : fallback;
  } catch {
    return fallback;
  }
}

export function saveShellWidth(key: string, value: number): void {
  try {
    window.localStorage.setItem(key, String(value));
  } catch {
    // The width still lasts for this window when storage is unavailable.
  }
}


// The folder the workspace opened last. On desktop boot it is reconciled against registered
// project paths so the selected project and conversation cannot point at different folders.
export const ROOT_KEY = "dream-command.workspace-root";
export const THEME_KEY = "dream-command.theme";
export const DEFAULT_MODE_KEY = "dream-command.default-workspace-mode";
export const PLACE_KEY = "dream-command.place";
export const PLACE_MODES = ["command", "ide", "analytics", "zen", "timeline", "board"] as const;
export const PLACE_PANELS = ["overview", "files", "sessions", "agents", "templates", "connections", "workflows", "studio-runs", "tasks", "audit", "gate"] as const;

export function readPlace(): { mode: AvailableWorkspaceMode; tabs: AvailableWorkspaceMode[]; panel: PanelId | null } | null {
  try {
    const raw = JSON.parse(window.localStorage.getItem(PLACE_KEY) ?? "null") as { mode?: unknown; tabs?: unknown; panel?: unknown } | null;
    if (!raw || typeof raw.mode !== "string" || !PLACE_MODES.includes(raw.mode as AvailableWorkspaceMode)) return null;
    const mode = raw.mode as AvailableWorkspaceMode;
    const tabs = Array.isArray(raw.tabs) ? raw.tabs.filter((item): item is AvailableWorkspaceMode => typeof item === "string" && PLACE_MODES.includes(item as AvailableWorkspaceMode)) : [];
    const panel = raw.panel === null || raw.panel === undefined ? null : typeof raw.panel === "string" && PLACE_PANELS.includes(raw.panel as PanelId) ? raw.panel as PanelId : null;
    return { mode, tabs: tabs.includes(mode) ? tabs : [mode, ...tabs], panel };
  } catch {
    return null;
  }
}

export function readDefaultMode(): AvailableWorkspaceMode {
  try {
    const saved = window.localStorage.getItem(DEFAULT_MODE_KEY);
    return saved === "ide" || saved === "analytics" || saved === "zen" || saved === "timeline" || saved === "board" ? saved : "command";
  } catch {
    return "command";
  }
}

export function readTheme(): "dark" | "light" {
  try {
    return window.localStorage.getItem(THEME_KEY) === "light" ? "light" : "dark";
  } catch {
    return "dark";
  }
}

export function readRoot(): string {
  try {
    return window.localStorage.getItem(ROOT_KEY) ?? "";
  } catch {
    return "";
  }
}

export function writeRoot(root: string): void {
  try {
    window.localStorage.setItem(ROOT_KEY, root);
  } catch {
    // the folder is then remembered only until the window closes
  }
}

