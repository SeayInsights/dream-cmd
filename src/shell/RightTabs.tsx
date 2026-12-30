import { PanelRightClose } from "lucide-react";
import type { PanelId } from "../components/TopBar";
import { IconButton, Tabs } from "../ui";

/** The tabs of the one right-hand container. Work is the conversation's own work (its open work orders and hand-offs); the rest are the pages that sit beside the conversation. */
const MAIN: { id: PanelId; label: string }[] = [
  { id: "sessions", label: "Work" },
  { id: "overview", label: "Overview" },
  { id: "files", label: "Files" },
  { id: "gate", label: "Gate" },
  { id: "agents", label: "Agents" },
  { id: "templates", label: "Skills" },
  { id: "workflows", label: "Workflows" },
  { id: "connections", label: "Connections" }
];
/** A page with no tab of its own: while it is open it is shown as a tab at the end, and choosing another tab replaces it. */
const OTHER: Partial<Record<PanelId, string>> = { tasks: "Tasks" };

export function RightTabs({ panel, onSelect, onHide }: { panel: PanelId | null; onSelect: (panel: PanelId) => void; onHide: () => void }) {
  const current: PanelId = panel ?? "sessions";
  const other = OTHER[current];
  const items = other ? [...MAIN, { id: current, label: other }] : MAIN;
  return (
    <div className="rc-tabs">
      <Tabs label="Side panel" items={items} value={current} onChange={(id) => onSelect(id as PanelId)} />
      <IconButton label="Hide side panel" onClick={onHide}><PanelRightClose size={16} aria-hidden="true" /></IconButton>
    </div>
  );
}
