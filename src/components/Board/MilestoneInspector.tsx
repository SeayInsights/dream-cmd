import type { GraphMilestone, GraphWorkOrder } from "../TasksPanel/workOrderGraph";

/** The first drill-down level: a milestone, how far along it is, and its work orders. Choosing one goes down to the work order and its tasks. */
export function MilestoneInspector({ milestone, work, onSelectWork }: { milestone: GraphMilestone; work: GraphWorkOrder[]; onSelectWork: (id: string) => void }) {
  const open = work.filter((item) => item.status !== "cancelled");
  const closed = open.filter((item) => item.status === "closed").length;
  const percent = open.length ? Math.round((closed / open.length) * 100) : 0;
  return <>
    <div className="board-inspector-head">
      <div className="board-breadcrumb">Milestone</div>
      <h3>{milestone.title}</h3>
      <span className="board-status">{milestone.status || "No status"}</span>
    </div>
    <div className="board-progress" role="img" aria-label={`${closed} of ${open.length} work orders closed`}><span style={{ width: `${percent}%` }} /></div>
    <p className="board-muted">{closed} of {open.length} work orders closed ({percent}%)</p>
    <h4>Work orders <span>{open.length}</span></h4>
    {open.length ? <ol className="board-task-list">{open.map((item) => <li key={item.id}><button type="button" onClick={() => onSelectWork(item.id)}><span aria-hidden="true">{item.status === "closed" ? "✓" : "○"}</span><span>{item.title}<small>{item.status}</small></span></button></li>)}</ol> : <p className="board-muted">No work orders in this milestone.</p>}
  </>;
}
