/** Every page the top bar can open. One is open at a time, and Messages is where the window starts. */
export type Place =
  | "messages" | "overview"
  | "board" | "timeline" | "gantt"
  | "agents" | "templates" | "workflows" | "connections"
  | "analytics" | "studio-runs" | "audit"
  | "gate";

export interface PlaceGroup { id: string; label: string; items: { place: Place; label: string }[] }

/** The groups of the top bar, in the order of the agreed prototype. Messages, Overview and Gate stand alone; these three open as menus. */
export const PLACE_GROUPS: PlaceGroup[] = [
  { id: "plan", label: "Plan", items: [{ place: "board", label: "Board" }, { place: "timeline", label: "Timeline" }, { place: "gantt", label: "Gantt" }] },
  { id: "agents", label: "Agents", items: [{ place: "agents", label: "Agents" }, { place: "templates", label: "Templates and skills" }, { place: "workflows", label: "Workflows" }, { place: "connections", label: "Connections" }] },
  { id: "insights", label: "Insights", items: [{ place: "analytics", label: "Analytics" }, { place: "studio-runs", label: "Verified runs" }, { place: "audit", label: "Audit log" }] }
];
