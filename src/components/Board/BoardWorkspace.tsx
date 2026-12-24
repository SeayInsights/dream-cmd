import { useEffect, useMemo, useState } from "react";
import { planWorkOrders } from "../TasksPanel/plan";
import { tauriWorkOrderGraphClient } from "../TasksPanel/tauriWorkOrders";
import type { GraphTask, GraphWorkOrder, WorkOrderGraph, WorkOrderGraphClient } from "../TasksPanel/workOrderGraph";
import "./BoardWorkspace.css";

type Column = "ready" | "progress" | "review" | "waiting" | "done";
const columns: { id: Column; title: string }[] = [
  { id: "ready", title: "Ready" },
  { id: "progress", title: "In progress" },
  { id: "review", title: "Review" },
  { id: "waiting", title: "Waiting / blocked" },
  { id: "done", title: "Done" }
];

export interface BoardWorkspaceProps {
  projectId: string | null;
  projectName?: string;
  client?: WorkOrderGraphClient;
  onOpenChat?: () => void;
}

function columnFor(work: GraphWorkOrder, ready: Set<string>): Column {
  if (work.status === "closed") return "done";
  if (work.status === "blocked" || (work.status === "created" && !ready.has(work.id))) return "waiting";
  if (work.status === "in_progress") return "progress";
  if (work.status === "in_review" || work.status === "pushed" || work.status === "ci_issues") return "review";
  return "ready";
}

function ordered(a: GraphWorkOrder, b: GraphWorkOrder): number {
  if ((a.sequenceOrder === null) !== (b.sequenceOrder === null)) return a.sequenceOrder === null ? 1 : -1;
  if (a.sequenceOrder !== b.sequenceOrder) return (a.sequenceOrder ?? 0) - (b.sequenceOrder ?? 0);
  return a.createdAt.localeCompare(b.createdAt) || a.id.localeCompare(b.id);
}

function completedTasks(tasks: GraphTask[]): number {
  return tasks.filter((task) => task.status === "complete" || task.status === "done").length;
}

export function BoardWorkspace({ projectId, projectName, client = tauriWorkOrderGraphClient, onOpenChat }: BoardWorkspaceProps) {
  const [result, setResult] = useState<{ projectId: string; graph: WorkOrderGraph } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [reading, setReading] = useState(false);
  const [refreshKey, setRefreshKey] = useState(0);
  const [milestoneId, setMilestoneId] = useState("");
  const [workType, setWorkType] = useState("");
  const [query, setQuery] = useState("");
  const [selectedWorkId, setSelectedWorkId] = useState<string | null>(null);
  const [selectedTaskId, setSelectedTaskId] = useState<string | null>(null);

  useEffect(() => {
    setMilestoneId("");
    setWorkType("");
    setSelectedWorkId(null);
    setSelectedTaskId(null);
  }, [projectId]);

  useEffect(() => {
    if (projectId === null) return;
    let active = true;
    setReading(true);
    client.graph(projectId).then((graph) => {
      if (!active) return;
      setResult({ projectId, graph });
      setError(null);
      setReading(false);
    }, (cause: unknown) => {
      if (!active) return;
      setError(cause instanceof Error ? cause.message : String(cause));
      setReading(false);
    });
    return () => { active = false; };
  }, [client, projectId, refreshKey]);

  const graph = result?.projectId === projectId ? result.graph : null;
  const boardReady = graph !== null && graph.closedWorkOrders !== undefined && graph.cancelledWorkOrders !== undefined && graph.tasks !== undefined;
  const model = useMemo(() => {
    if (!boardReady || graph === null) return null;
    const all = [...graph.workOrders, ...(graph.closedWorkOrders ?? []), ...(graph.cancelledWorkOrders ?? [])];
    const tasks = graph.tasks ?? [];
    const tasksByWork = new Map<string, GraphTask[]>();
    for (const task of tasks) {
      const group = tasksByWork.get(task.workOrderId) ?? [];
      group.push(task);
      tasksByWork.set(task.workOrderId, group);
    }
    const ready = new Set(planWorkOrders(graph).rows.filter((row) => row.ready).map((row) => row.id));
    const needle = query.trim().toLocaleLowerCase();
    const matching = all.filter((work) => {
      if (milestoneId && work.milestoneId !== milestoneId) return false;
      if (workType && work.workOrderType !== workType) return false;
      if (!needle) return true;
      return `${work.id} ${work.title}`.toLocaleLowerCase().includes(needle) ||
        (tasksByWork.get(work.id) ?? []).some((task) => `${task.id} ${task.title}`.toLocaleLowerCase().includes(needle));
    });
    const active = matching.filter((work) => work.status !== "cancelled");
    const cancelled = matching.filter((work) => work.status === "cancelled").sort(ordered);
    const lanes = graph.milestones
      .filter((milestone) => !milestoneId || milestone.id === milestoneId)
      .map((milestone) => ({ id: milestone.id, title: milestone.title, status: milestone.status, work: active.filter((item) => item.milestoneId === milestone.id).sort(ordered), cancelled: cancelled.filter((item) => item.milestoneId === milestone.id) }));
    const known = new Set(graph.milestones.map((milestone) => milestone.id));
    const withoutMilestone = active.filter((work) => !known.has(work.milestoneId)).sort(ordered);
    const cancelledWithoutMilestone = cancelled.filter((work) => !known.has(work.milestoneId));
    if (!milestoneId && (withoutMilestone.length > 0 || cancelledWithoutMilestone.length > 0)) lanes.push({ id: "", title: "No milestone", status: "", work: withoutMilestone, cancelled: cancelledWithoutMilestone });
    return { all, tasksByWork, ready, lanes, cancelled, visibleCount: active.length };
  }, [boardReady, graph, milestoneId, query, workType]);

  const selectedWork = model?.all.find((work) => work.id === selectedWorkId) ?? null;
  const selectedTasks = selectedWork ? model?.tasksByWork.get(selectedWork.id) ?? [] : [];
  const selectedTask = selectedTasks.find((task) => task.id === selectedTaskId) ?? null;
  const selectedMilestone = graph?.milestones.find((item) => item.id === selectedWork?.milestoneId);
  const workTypes = useMemo(() => {
    if (!graph) return [];
    const values = new Set<string>();
    for (const work of [...graph.workOrders, ...(graph.closedWorkOrders ?? []), ...(graph.cancelledWorkOrders ?? [])]) {
      if (work.workOrderType) values.add(work.workOrderType);
    }
    return [...values].sort();
  }, [graph]);
  const columnCount = (id: Column) => model?.lanes.reduce((sum, lane) => sum + lane.work.filter((work) => columnFor(work, model.ready) === id).length, 0) ?? 0;

  return <section className="board-workspace" aria-label="Kanban board">
    <header className="board-header">
      <div><span className="board-eyebrow">{projectName ?? "Project"}</span><h2>Board</h2></div>
      <div className="board-header-actions">
        <button type="button" onClick={() => setRefreshKey((value) => value + 1)} disabled={projectId === null || reading}>Refresh</button>
        {onOpenChat ? <button type="button" onClick={onOpenChat}>Open conversation</button> : null}
      </div>
    </header>
    {projectId === null ? <p className="board-message">Select a project to see its work.</p> : null}
    {reading ? <p className="board-message" role="status">{graph ? "Refreshing board…" : "Reading board…"}</p> : null}
    {error ? <p className="board-message board-error" role="alert">{graph ? `Could not refresh: ${error}. Showing the last read.` : `Could not read the board: ${error}`}</p> : null}
    {graph && !boardReady ? <p className="board-message" role="status">This Dream Command runtime does not provide complete board data yet.</p> : null}
    {model && graph ? <>
      <div className="board-body">
        <aside className="board-filters" aria-label="Board filters">
          <label>Milestone <select value={milestoneId} onChange={(event) => setMilestoneId(event.target.value)}>
            <option value="">All milestones</option>
            {graph.milestones.map((milestone) => <option key={milestone.id} value={milestone.id}>{milestone.title}</option>)}
          </select></label>
          <label>Type <select aria-label="Type" value={workType} onChange={(event) => setWorkType(event.target.value)}>
            <option value="">All types</option>
            {workTypes.map((type) => <option key={type} value={type}>{type}</option>)}
          </select></label>
          <label>Find work <input type="search" value={query} onChange={(event) => setQuery(event.target.value)} placeholder="Work order or task" /></label>
          <span className="board-count">{model.visibleCount} work orders · {model.cancelled.length} cancelled</span>
        </aside>
        <div className="board-scroller" tabIndex={0} aria-label="Milestone status board">
          <div className="board-column-heads" aria-hidden="true">{columns.map((column) => <span key={column.id}>{column.title}<em>{columnCount(column.id)}</em></span>)}</div>
          {model.lanes.map((lane) => <section className="board-lane" key={lane.id || "unassigned"} aria-label={`Milestone ${lane.title}`}>
            <h3>{lane.title}<small>{lane.work.filter((work) => work.status === "closed").length}/{lane.work.length} closed{lane.status ? ` · ${lane.status}` : ""}</small></h3>
            <div className="board-lane-columns">
              {columns.map((column) => <div className="board-cell" key={column.id} aria-label={`${lane.title}: ${column.title}`}>
                {lane.work.filter((work) => columnFor(work, model.ready) === column.id).map((work) => {
                  const workTasks = model.tasksByWork.get(work.id) ?? [];
                  return <button type="button" className="board-work-row" key={work.id} aria-pressed={work.id === selectedWorkId} onClick={() => { setSelectedWorkId(work.id); setSelectedTaskId(null); }}>
                    <span className="board-work-id">{work.id.slice(0, 8)}</span>
                    <strong>{work.title}</strong>
                    <span className="board-work-meta">{work.status}{workTasks.length ? ` · ${completedTasks(workTasks)}/${workTasks.length} tasks` : ""}</span>
                  </button>;
                })}
              </div>)}
            </div>
            {lane.cancelled.length > 0 ? <details className="board-cancelled">
              <summary>Cancelled work orders ({lane.cancelled.length})</summary>
              <div className="board-cancelled-list">{lane.cancelled.map((work) => <button type="button" key={work.id} aria-pressed={work.id === selectedWorkId} onClick={() => { setSelectedWorkId(work.id); setSelectedTaskId(null); }}><span>{work.id.slice(0, 8)}</span><strong>{work.title}</strong><small>cancelled</small></button>)}</div>
            </details> : null}
          </section>)}
          {model.lanes.length === 0 ? <p className="board-message">No milestones match this filter.</p> : null}
        </div>
        <aside className="board-inspector" aria-label="Board details">
          {selectedWork ? <>
            <div className="board-breadcrumb">{selectedMilestone?.title ?? "No milestone"} / {selectedWork.id.slice(0, 8)}{selectedTask ? ` / ${selectedTask.id.slice(0, 8)}` : ""}</div>
            <h3>{selectedTask?.title ?? selectedWork.title}</h3>
            <dl><div><dt>Status</dt><dd>{selectedTask?.status ?? selectedWork.status}</dd></div>
              <div><dt>Work order</dt><dd>{selectedWork.id}</dd></div>
              <div><dt>Milestone</dt><dd>{selectedMilestone?.title ?? "None"}</dd></div>
              <div><dt>Type</dt><dd>{selectedWork.workOrderType || "Unspecified"}</dd></div>
              {selectedWork.blockReason ? <div><dt>Blocker</dt><dd>{selectedWork.blockReason}</dd></div> : null}
              {selectedWork.dependsOn.length ? <div><dt>Depends on</dt><dd>{selectedWork.dependsOn.map((id) => graph.referenced.find((item) => item.id === id)?.title ?? model.all.find((item) => item.id === id)?.title ?? id.slice(0, 8)).join(", ")}</dd></div> : null}
            </dl>
            <h4>Tasks <span>{completedTasks(selectedTasks)}/{selectedTasks.length}</span></h4>
            {selectedTasks.length ? <ol className="board-task-list">{selectedTasks.map((task) => <li key={task.id}><button type="button" aria-pressed={task.id === selectedTaskId} onClick={() => setSelectedTaskId(task.id)}><span aria-hidden="true">{task.status === "complete" || task.status === "done" ? "✓" : "○"}</span><span>{task.title}<small>{task.status}</small></span></button></li>)}</ol> : <p className="board-muted">No tasks recorded for this work order.</p>}
          </> : <p className="board-muted">Choose a work order to see its tasks and dependencies.</p>}
        </aside>
      </div>
    </> : null}
  </section>;
}
