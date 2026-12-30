import { useEffect, useState } from "react";
import { PanelRightClose } from "lucide-react";
import type { PanelId } from "../components/TopBar";
import { IconButton, Tabs } from "../ui";
import { PANEL_GROUPS, SIDE_TABS_KEY, groupOf, readRememberedTabs, type PanelGroup } from "./panelGroups";

/** A page with no tab of its own: while it is open it is shown as a tab at the end, and choosing another tab replaces it. */
const OTHER: Partial<Record<PanelId, string>> = { tasks: "Tasks" };

/** The tabs of the one right-hand container, in two groups: Dev (files, changes, terminal, work orders, gate) and Agentic (agents, skills, workflows, connections, hand-offs). Each group comes back to the tab it was last on. */
export function RightTabs({ panel, onSelect, onHide }: { panel: PanelId | null; onSelect: (panel: PanelId) => void; onHide: () => void }) {
  const current: PanelId = panel ?? "sessions";
  const group = groupOf(current);
  const [remembered, setRemembered] = useState(readRememberedTabs);
  useEffect(() => {
    if (OTHER[current]) return;
    setRemembered((held) => {
      if (held[group] === current) return held;
      const next = { ...held, [group]: current };
      try { window.localStorage.setItem(SIDE_TABS_KEY, JSON.stringify(next)); } catch { /* it lasts for this window */ }
      return next;
    });
  }, [current, group]);
  const tabs = PANEL_GROUPS.find((item) => item.id === group)!.tabs;
  const other = OTHER[current];
  const items = other ? [...tabs, { id: current, label: other }] : tabs;
  return (
    <div className="rc-head">
      <div className="rc-tabs rc-groups">
        <Tabs label="Side panel group" items={PANEL_GROUPS.map(({ id, label }) => ({ id, label }))} value={group} onChange={(id) => onSelect(remembered[id as PanelGroup])} />
        <IconButton label="Hide side panel" onClick={onHide}><PanelRightClose size={16} aria-hidden="true" /></IconButton>
      </div>
      <div className="rc-tabs">
        <Tabs label="Side panel" items={items} value={current} onChange={(id) => onSelect(id as PanelId)} />
      </div>
    </div>
  );
}
