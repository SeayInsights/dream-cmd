import { useState } from "react";
import { PanelRightClose, PanelRightOpen } from "lucide-react";
import type { DreamCommandDashboardData, DreamProject } from "../api/types";
import { latestOpenWork } from "../api/nextAction";
import { roomQueue } from "../api/roomQueue";
import { ResizeHandle } from "../components/ResizeHandle/ResizeHandle";

export const IDE_INSPECTOR_KEY = "dream-command.ide.project-inspector";
export interface IdeInspectorLayout { width: number; collapsed: boolean }
export function readIdeInspectorLayout(): IdeInspectorLayout {
  try {
    const saved = JSON.parse(window.localStorage.getItem(IDE_INSPECTOR_KEY) ?? "null") as Partial<IdeInspectorLayout> | null;
    return {
      width: typeof saved?.width === "number" && Number.isFinite(saved.width) ? Math.min(420, Math.max(220, Math.round(saved.width))) : 280,
      collapsed: saved?.collapsed === true
    };
  } catch {
    return { width: 280, collapsed: false };
  }
}

export function IdeInspector({ data, selectedProject }: { data: DreamCommandDashboardData; selectedProject: DreamProject }) {
  const [layout, setLayout] = useState(readIdeInspectorLayout);
  const [saveError, setSaveError] = useState(false);
  const changeLayout = (next: IdeInspectorLayout) => {
    setLayout(next);
    try {
      window.localStorage.setItem(IDE_INSPECTOR_KEY, JSON.stringify(next));
      setSaveError(false);
    } catch {
      setSaveError(true);
    }
  };
  const queue = roomQueue(data.workOrders.workOrders, selectedProject.id);
  const latest = latestOpenWork(data.workOrders.workOrders, selectedProject.id);
  return (
    <aside className={`ide-inspector${layout.collapsed ? " is-collapsed" : ""}`} aria-label="Project inspector" style={{ width: layout.collapsed ? 48 : layout.width }}>
      {!layout.collapsed ? <ResizeHandle label="Resize project inspector" value={layout.width} min={220} max={420} reverse onChange={(width) => changeLayout({ ...layout, width })} /> : null}
      <button className="ide-inspector-toggle" type="button" aria-expanded={!layout.collapsed} aria-controls="ide-inspector-content" aria-label={layout.collapsed ? "Show project inspector" : "Hide project inspector"} title={layout.collapsed ? "Show project inspector" : "Hide project inspector"} onClick={() => changeLayout({ ...layout, collapsed: !layout.collapsed })}>
        {layout.collapsed ? <PanelRightOpen size={18} aria-hidden="true" /> : <PanelRightClose size={18} aria-hidden="true" />}
      </button>
      {saveError ? <p role="alert" className="ide-inspector-save-error">This inspector layout could not be saved for next time.</p> : null}
      <div id="ide-inspector-content" className="ide-inspector-content" hidden={layout.collapsed}>
      <span className="section-label">Project context</span>
      <h2>{selectedProject.name}</h2>
      <p>{selectedProject.summary}</p>
      <div className="ide-inspector-section">
        <span className="section-label">Current signals</span>
        {selectedProject.signals.length ? (
          selectedProject.signals.map((signal) => <div key={signal} className="ide-signal">{signal}</div>)
        ) : (
          <p>No project signals available.</p>
        )}
      </div>
      <div className="ide-inspector-section">
        <span className="section-label">Next work</span>
        {latest ? (
          <p>
            <strong>{latest.title}</strong>
            <br />
            {latest.status}
          </p>
        ) : (
          <p>No open work orders for this project.</p>
        )}
        {queue.hidden > 0 ? <small>{queue.hidden} more open work orders</small> : null}
      </div>
      <div className="ide-inspector-section">
        <span className="section-label">Source</span>
        <p>{data.status.authority.canonicalSource}</p>
      </div>
      </div>
    </aside>
  );
}

