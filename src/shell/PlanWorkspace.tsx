import { useEffect, useState } from "react";
import { BoardWorkspace, type BoardWorkspaceProps } from "../components/Board/BoardWorkspace";
import { TimelineWorkspace, type TimelineReader } from "../components/Timeline";
import { Select } from "../ui";
import "./PlanWorkspace.css";

export type PlanView = "board" | "timeline" | "gantt";

const VIEWS: { id: PlanView; label: string }[] = [
  { id: "board", label: "Board" },
  { id: "timeline", label: "Timeline" },
  { id: "gantt", label: "Gantt" }
];

export interface PlanWorkspaceProps extends Omit<BoardWorkspaceProps, "view"> {
  timeline: TimelineReader;
  onOpenProject?: (projectId: string) => void;
  onOpenTasks?: (projectId: string) => void;
  /** The top bar asked for one drawing. `ask` counts, so asking for the same one again still shows it. */
  showView?: { view: PlanView; ask: number } | null;
  /** The drawing now shown, for the top bar to mark. */
  onViewChange?: (view: PlanView) => void;
}

/**
 * One place for planning: the same work drawn as a Board, as a Gantt, or as the recorded Timeline. The view menu picks the drawing; the
 * Board and the Gantt share one read and one drill-down panel (milestone, work orders, tasks), the Timeline keeps its own scope and range.
 */
export function PlanWorkspace({ timeline, onOpenProject, onOpenTasks, showView, onViewChange, ...board }: PlanWorkspaceProps) {
  const [view, setView] = useState<PlanView>("board");
  // The Timeline reads on first use and then keeps its range while another view is open.
  const [timelineShown, setTimelineShown] = useState(false);
  const choose = (next: PlanView) => { if (next === "timeline") setTimelineShown(true); setView(next); onViewChange?.(next); };
  useEffect(() => { if (showView) choose(showView.view); }, [showView?.ask]);
  return <section className="plan-workspace" aria-label="Plan">
    <header className="plan-header">
      <label>View <Select aria-label="Plan view" value={view} onChange={(event) => choose(event.target.value as PlanView)}>
        {VIEWS.map((item) => <option key={item.id} value={item.id}>{item.label}</option>)}
      </Select></label>
    </header>
    <div className="plan-body" hidden={view === "timeline"}><BoardWorkspace {...board} view={view === "gantt" ? "gantt" : "board"} /></div>
    {timelineShown ? <div className="plan-body" hidden={view !== "timeline"}>
      <TimelineWorkspace client={timeline} projectId={board.projectId} projectName={board.projectName} projects={board.projects} onOpenProject={onOpenProject} onOpenTasks={onOpenTasks} />
    </div> : null}
  </section>;
}
