import type { PanelId } from "../components/TopBar";

/** The two groups of the side panel: tools for the work itself, and tools for the agents that do it. */
export type PanelGroup = "dev" | "agentic";

export const PANEL_GROUPS: { id: PanelGroup; label: string; tabs: { id: PanelId; label: string }[] }[] = [
  { id: "dev", label: "Dev", tabs: [
    { id: "files", label: "Files" },
    { id: "changes", label: "Changes" },
    { id: "review", label: "Review" },
    { id: "map", label: "Map" },
    { id: "terminal", label: "Terminal" },
    { id: "sessions", label: "Work orders" },
    { id: "gate", label: "Gate" }
  ] },
  { id: "agentic", label: "Agentic", tabs: [
    { id: "agents", label: "Agents" },
    { id: "templates", label: "Skills" },
    { id: "workflows", label: "Workflows" },
    { id: "connections", label: "Connections" },
    { id: "handoffs", label: "Hand-offs" }
  ] }
];

/** The group a tab belongs to. A page with no tab of its own (Tasks) counts as Dev. */
export function groupOf(panel: PanelId | null): PanelGroup {
  return PANEL_GROUPS[1].tabs.some((tab) => tab.id === panel) ? "agentic" : "dev";
}

/** The tabs that are one folder's workspace: they share the Files panel's folder, editor and shell. */
export const WORKSPACE_TABS = ["files", "changes", "review", "map", "terminal"] as const;
export type WorkspaceTab = (typeof WORKSPACE_TABS)[number];
export const isWorkspaceTab = (panel: PanelId | null): panel is WorkspaceTab => (WORKSPACE_TABS as readonly string[]).includes(panel ?? "");

export const SIDE_TABS_KEY = "dream-command.side-panel-tabs";

/** The last tab open in each group, so that switching group comes back to where the owner was. */
export function readRememberedTabs(): Record<PanelGroup, PanelId> {
  const fallback: Record<PanelGroup, PanelId> = { dev: "files", agentic: "agents" };
  try {
    const raw = JSON.parse(window.localStorage.getItem(SIDE_TABS_KEY) ?? "null") as Partial<Record<PanelGroup, unknown>> | null;
    for (const group of PANEL_GROUPS) {
      const saved = raw?.[group.id];
      if (typeof saved === "string" && group.tabs.some((tab) => tab.id === saved)) fallback[group.id] = saved as PanelId;
    }
  } catch { /* the defaults hold */ }
  return fallback;
}
