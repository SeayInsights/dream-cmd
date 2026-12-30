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
export const PLACE_MODES = ["command", "ide", "analytics", "zen", "board"] as const;
export const PLACE_PANELS = ["overview", "files", "sessions", "agents", "templates", "connections", "workflows", "studio-runs", "tasks", "audit", "gate"] as const;

export function readPlace(): { mode: AvailableWorkspaceMode; tabs: AvailableWorkspaceMode[]; panel: PanelId | null } | null {
  try {
    const raw = JSON.parse(window.localStorage.getItem(PLACE_KEY) ?? "null") as { mode?: unknown; tabs?: unknown; panel?: unknown } | null;
    // The Timeline tab became a view inside Plan, so a place saved on it reopens Plan.
    const legacy = (value: unknown) => value === "timeline" ? "board" : value;
    if (!raw || typeof legacy(raw.mode) !== "string" || !PLACE_MODES.includes(legacy(raw.mode) as AvailableWorkspaceMode)) return null;
    const mode = legacy(raw.mode) as AvailableWorkspaceMode;
    const tabs = Array.isArray(raw.tabs) ? [...new Set(raw.tabs.map(legacy))].filter((item): item is AvailableWorkspaceMode => typeof item === "string" && PLACE_MODES.includes(item as AvailableWorkspaceMode)) : [];
    const panel = raw.panel === null || raw.panel === undefined ? null : typeof raw.panel === "string" && PLACE_PANELS.includes(raw.panel as PanelId) ? raw.panel as PanelId : null;
    return { mode, tabs: tabs.includes(mode) ? tabs : [mode, ...tabs], panel };
  } catch {
    return null;
  }
}

export function readDefaultMode(): AvailableWorkspaceMode {
  try {
    const saved = window.localStorage.getItem(DEFAULT_MODE_KEY);
    return saved === "ide" || saved === "analytics" || saved === "zen" || saved === "board" ? saved : saved === "timeline" ? "board" : "command";
  } catch {
    return "command";
  }
}

export type ThemeSetting = "dark" | "light" | "system";

export function readTheme(): ThemeSetting {
  try {
    const saved = window.localStorage.getItem(THEME_KEY);
    return saved === "light" || saved === "system" ? saved : "dark";
  } catch {
    return "dark";
  }
}

export const TEXT_SIZE_KEY = "dream-command.text-size";
/** Percent steps the window text can be at. 100 is the size the app was drawn for. */
export const TEXT_SIZES = [85, 100, 115, 130, 150] as const;

export function readTextSize(): number {
  try {
    const saved = Number(window.localStorage.getItem(TEXT_SIZE_KEY));
    return (TEXT_SIZES as readonly number[]).includes(saved) ? saved : 100;
  } catch {
    return 100;
  }
}

/** The next size up (1) or down (-1), or back to 100 (0). It stops at the ends. */
export function stepTextSize(current: number, direction: -1 | 0 | 1): number {
  if (direction === 0) return 100;
  const index = (TEXT_SIZES as readonly number[]).indexOf(current);
  const at = index === -1 ? (TEXT_SIZES as readonly number[]).indexOf(100) : index;
  return TEXT_SIZES[Math.min(TEXT_SIZES.length - 1, Math.max(0, at + direction))];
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

