import { useEffect, useMemo, useRef, useState } from "react";
import { planWorkOrders } from "../TasksPanel/plan";
import { tauriWorkOrderGraphClient } from "../TasksPanel/tauriWorkOrders";
import type { GraphTask, GraphWorkOrder, WorkOrderGraph, WorkOrderGraphClient } from "../TasksPanel/workOrderGraph";
import { tauriBoardWriteClient, type BoardChangeAction, type BoardTransitionAction, type BoardWriteClient } from "./boardWrites";
import "./BoardWorkspace.css";

type Column = "ready" | "progress" | "review" | "waiting" | "done";
const columns: { id: Column; title: string }[] = [
  { id: "ready", title: "Ready" },
  { id: "progress", title: "In progress" },
  { id: "review", title: "Review" },
  { id: "waiting", title: "Waiting / blocked" },
  { id: "done", title: "Done" }
];

const pendingActionLabels: Record<string, string> = {
  review: "review", pushed: "publish", block: "block", unblock: "unblock",
  set_order: "ordering", add_dep: "dependency", remove_dep: "dependency"
};

function pendingActionLabel(action: string): string {
  return pendingActionLabels[action] ?? "Board";
}

export interface BoardWorkspaceProps {
  projectId: string | null;
  projectName?: string;
  client?: WorkOrderGraphClient;
  writer?: BoardWriteClient;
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

export function BoardWorkspace({ projectId, projectName, client = tauriWorkOrderGraphClient, writer = tauriBoardWriteClient, onOpenChat }: BoardWorkspaceProps) {
  const [result, setResult] = useState<{ projectId: string; graph: WorkOrderGraph } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [reading, setReading] = useState(false);
  const [refreshKey, setRefreshKey] = useState(0);
  const [milestoneId, setMilestoneId] = useState("");
  const [query, setQuery] = useState("");
  const [selectedWorkId, setSelectedWorkId] = useState<string | null>(null);
  const [selectedTaskId, setSelectedTaskId] = useState<string | null>(null);
  const [pendingDoneId, setPendingDoneId] = useState<string | null>(null);
  const [closeReason, setCloseReason] = useState("");
  const [writeError, setWriteError] = useState<string | null>(null);
  const [writing, setWriting] = useState(false);
  const [pendingEvent, setPendingEvent] = useState<{ action: string } | null>(null);
  const [checkingPending, setCheckingPending] = useState(false);
  const [pendingReadError, setPendingReadError] = useState<string | null>(null);
  const [reasonedCloseSupported, setReasonedCloseSupported] = useState<boolean | null>(writer.capabilities ? null : true);
  const [governedSupported, setGovernedSupported] = useState<boolean | null>(writer.capabilities ? null : Boolean(writer.change));
  const [orderDraft, setOrderDraft] = useState("");
  const [blockDraft, setBlockDraft] = useState("");
  const [dependencyDraft, setDependencyDraft] = useState("");
  const decisionRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    setMilestoneId("");
    setSelectedWorkId(null);
    setSelectedTaskId(null);
    setPendingDoneId(null);
    setCloseReason("");
    setWriteError(null);
    setPendingEvent(null);
    setPendingReadError(null);
  }, [projectId]);

  useEffect(() => {
    if (!pendingDoneId) return;
    const previous = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    decisionRef.current?.querySelector<HTMLButtonElement>("button:not(:disabled)")?.focus();
    return () => previous?.focus();
  }, [pendingDoneId]);

  useEffect(() => {
    if (!writer.capabilities) { setReasonedCloseSupported(true); setGovernedSupported(Boolean(writer.change)); return; }
    setReasonedCloseSupported(null);
    setGovernedSupported(null);
    let active = true;
    writer.capabilities().then((capabilities) => { if (active) { setReasonedCloseSupported(capabilities.reasonedClose); setGovernedSupported(Boolean(capabilities.governedBoardChanges)); } },
      () => { if (active) { setReasonedCloseSupported(false); setGovernedSupported(false); } });
    return () => { active = false; };
  }, [writer]);

  useEffect(() => {
    setOrderDraft(selectedWork?.sequenceOrder?.toString() ?? "");
    setBlockDraft(selectedWork?.blockReason ?? "");
    setDependencyDraft("");
    setWriteError(null);
  }, [selectedWorkId]);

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
  }, [boardReady, graph, milestoneId, query]);

  const selectedWork = model?.all.find((work) => work.id === selectedWorkId) ?? null;

  useEffect(() => {
    if (!projectId || !selectedWorkId || !writer.pending || governedSupported !== true) { setPendingEvent(null); setCheckingPending(false); setPendingReadError(null); return; }
    let active = true;
    setCheckingPending(true);
    setPendingReadError(null);
    writer.pending(projectId, selectedWorkId).then((pending) => {
      if (active) { setPendingEvent(pending); setCheckingPending(false); setPendingReadError(null); }
    }, (cause: unknown) => {
      if (active) { setPendingEvent(null); setCheckingPending(false); setPendingReadError(`Could not read pending Board events: ${cause instanceof Error ? cause.message : String(cause)}. Refresh the Board before editing.`); }
    });
    return () => { active = false; };
  }, [projectId, selectedWorkId, writer, refreshKey, governedSupported]);
  const boardWriteBlocked = writing || checkingPending || pendingReadError !== null || pendingEvent !== null;
  const selectedTasks = selectedWork ? model?.tasksByWork.get(selectedWork.id) ?? [] : [];
  const selectedTask = selectedTasks.find((task) => task.id === selectedTaskId) ?? null;
  const selectedMilestone = graph?.milestones.find((item) => item.id === selectedWork?.milestoneId);
  const pendingDone = model?.all.find((work) => work.id === pendingDoneId) ?? null;

  const requestTransition = async (work: GraphWorkOrder, action: BoardTransitionAction) => {
    if (projectId === null || boardWriteBlocked) return;
    setWriting(true);
    setWriteError(null);
    try {
      await writer.transition({ projectId, workOrderId: work.id, expectedStatus: work.status,
        expectedUpdatedAt: work.updatedAt, action, ...(action === "closeWithReason" ? { reason: closeReason.trim() } : {}) });
      setPendingDoneId(null);
      setCloseReason("");
      setRefreshKey((value) => value + 1);
    } catch (cause: unknown) {
      setWriteError(cause instanceof Error ? cause.message : String(cause));
      setRefreshKey((value) => value + 1);
    } finally {
      setWriting(false);
    }
  };

  const requestChange = async (work: GraphWorkOrder, action: BoardChangeAction, value = "") => {
    if (projectId === null || boardWriteBlocked || !writer.change) return;
    setWriting(true);
    setWriteError(null);
    try {
      await writer.change({ projectId, workOrderId: work.id, expectedStatus: work.status,
        expectedUpdatedAt: work.updatedAt, action, value });
      setRefreshKey((current) => current + 1);
    } catch (cause: unknown) {
      setWriteError(cause instanceof Error ? cause.message : String(cause));
      setRefreshKey((value) => value + 1);
    } finally {
      setWriting(false);
    }
  };

  const retryPendingEvent = async () => {
    if (!projectId || !selectedWorkId || !writer.recover || writing) return;
    setWriting(true);
    setWriteError(null);
    try {
      await writer.recover(projectId, selectedWorkId);
      setPendingEvent(null);
      setPendingDoneId(null);
      setRefreshKey((value) => value + 1);
    } catch (cause: unknown) {
      setWriteError(cause instanceof Error ? cause.message : String(cause));
      setRefreshKey((value) => value + 1);
    } finally {
      setWriting(false);
    }
  };

  const openDoneDecision = (work: GraphWorkOrder) => {
    if (work.status === "closed" || work.status === "cancelled" || work.status === "deleted") return;
    setSelectedWorkId(work.id);
    setSelectedTaskId(null);
    setCloseReason("");
    setWriteError(null);
    setPendingDoneId(work.id);
  };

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
      <div className="board-controls">
        <label>Milestone <select value={milestoneId} onChange={(event) => setMilestoneId(event.target.value)}>
          <option value="">All milestones</option>
          {graph.milestones.map((milestone) => <option key={milestone.id} value={milestone.id}>{milestone.title}</option>)}
        </select></label>
        <label>Find work <input type="search" value={query} onChange={(event) => setQuery(event.target.value)} placeholder="Work order or task" /></label>
        <span className="board-count">{model.visibleCount} work orders · {model.cancelled.length} cancelled</span>
      </div>
      <div className="board-body">
        <div className="board-scroller" tabIndex={0} aria-label="Milestone status board">
          <div className="board-column-heads" aria-hidden="true">{columns.map((column) => <span key={column.id}>{column.title}</span>)}</div>
          {model.lanes.map((lane) => <section className="board-lane" key={lane.id || "unassigned"} aria-label={`Milestone ${lane.title}`}>
            <h3>{lane.title}<small>{lane.work.filter((work) => work.status === "closed").length}/{lane.work.length} closed{lane.status ? ` · ${lane.status}` : ""}</small></h3>
            <div className="board-lane-columns">
              {columns.map((column) => <div className="board-cell" key={column.id} aria-label={`${lane.title}: ${column.title}`}
                onDragOver={column.id === "done" ? (event) => event.preventDefault() : undefined}
                onDrop={column.id === "done" ? (event) => {
                  event.preventDefault();
                  const work = model.all.find((item) => item.id === event.dataTransfer.getData("text/plain"));
                  if (work) openDoneDecision(work);
                } : undefined}>
                {lane.work.filter((work) => columnFor(work, model.ready) === column.id).map((work) => {
                  const workTasks = model.tasksByWork.get(work.id) ?? [];
                  return <button type="button" className="board-work-row" key={work.id} aria-pressed={work.id === selectedWorkId}
                    draggable={work.status !== "closed"} onDragStart={(event) => event.dataTransfer.setData("text/plain", work.id)}
                    onClick={() => { setSelectedWorkId(work.id); setSelectedTaskId(null); }}>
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
            {selectedWork.status !== "closed" && selectedWork.status !== "cancelled" ? <button type="button" onClick={() => openDoneDecision(selectedWork)}>Move toward Done…</button> : null}
            {pendingReadError && !pendingDone ? <p role="alert" className="board-error">{pendingReadError}</p> : null}
            {writeError && !pendingDone ? <p role="alert" className="board-error">{writeError}</p> : null}
            {pendingEvent ? <div role="status" className="board-pending"><p>Dream Studio saved this {pendingActionLabel(pendingEvent.action)} change, but its event is still pending publication. Retry it before making another edit.</p><button type="button" disabled={writing || !writer.recover} onClick={() => void retryPendingEvent()}>Retry event publication</button></div> : null}
            {selectedWork.status !== "closed" && selectedWork.status !== "cancelled" && selectedWork.status !== "deleted" ? <section className="board-edit" aria-label="Edit work order">
              <h4>Edit work order</h4>
              {governedSupported === false ? <p className="board-muted">Install a Dream Studio version with governed Board edits to change order, blockers and dependencies here.</p> : null}
              <form onSubmit={(event) => { event.preventDefault(); void requestChange(selectedWork, "setOrder", orderDraft); }}>
                <label>Board order <input type="number" step="1" value={orderDraft} disabled={governedSupported !== true || boardWriteBlocked} onChange={(event) => setOrderDraft(event.target.value)} /></label>
                <button type="submit" disabled={governedSupported !== true || boardWriteBlocked || !/^-?\d+$/.test(orderDraft)}>Save order</button>
              </form>
              {selectedWork.status === "blocked" ? <button type="button" disabled={governedSupported !== true || boardWriteBlocked} onClick={() => void requestChange(selectedWork, "unblock")}>Unblock</button> : <form onSubmit={(event) => { event.preventDefault(); void requestChange(selectedWork, "block", blockDraft.trim()); }}>
                <label>Block reason <input value={blockDraft} disabled={governedSupported !== true || boardWriteBlocked} onChange={(event) => setBlockDraft(event.target.value)} /></label>
                <button type="submit" disabled={governedSupported !== true || boardWriteBlocked || !blockDraft.trim()}>Block</button>
              </form>}
              <form onSubmit={(event) => { event.preventDefault(); void requestChange(selectedWork, "addDep", dependencyDraft); }}>
                <label>Depends on <select value={dependencyDraft} disabled={governedSupported !== true || boardWriteBlocked} onChange={(event) => setDependencyDraft(event.target.value)}>
                  <option value="">Select work order</option>
                  {model.all.filter((item) => item.id !== selectedWork.id && !selectedWork.dependsOn.includes(item.id)).map((item) => <option key={item.id} value={item.id}>{item.title}</option>)}
                </select></label>
                <button type="submit" disabled={governedSupported !== true || boardWriteBlocked || !dependencyDraft}>Add dependency</button>
              </form>
              {selectedWork.dependsOn.map((id) => <div className="board-dependency" key={id}><span>{model.all.find((item) => item.id === id)?.title ?? id.slice(0, 8)}</span><button type="button" disabled={governedSupported !== true || boardWriteBlocked} onClick={() => void requestChange(selectedWork, "removeDep", id)}>Remove</button></div>)}
            </section> : null}
            <h4>Tasks <span>{completedTasks(selectedTasks)}/{selectedTasks.length}</span></h4>
            {selectedTasks.length ? <ol className="board-task-list">{selectedTasks.map((task) => <li key={task.id}><button type="button" aria-pressed={task.id === selectedTaskId} onClick={() => setSelectedTaskId(task.id)}><span aria-hidden="true">{task.status === "complete" || task.status === "done" ? "✓" : "○"}</span><span>{task.title}<small>{task.status}</small></span></button></li>)}</ol> : <p className="board-muted">No tasks recorded for this work order.</p>}
          </> : <p className="board-muted">Choose a work order to see its tasks and dependencies.</p>}
        </aside>
      </div>
    </> : null}
    {pendingDone ? <div className="board-decision-backdrop"><div className="board-decision" role="dialog" aria-modal="true" aria-labelledby="board-decision-title" tabIndex={-1} ref={decisionRef}
      onKeyDown={(event) => {
        if (event.key === "Escape" && !writing) { setPendingDoneId(null); setWriteError(null); return; }
        if (event.key !== "Tab") return;
        const focusable = Array.from(decisionRef.current?.querySelectorAll<HTMLElement>("button:not(:disabled), textarea:not(:disabled)") ?? []);
        if (!focusable.length) { event.preventDefault(); decisionRef.current?.focus(); return; }
        const first = focusable[0];
        const last = focusable[focusable.length - 1];
        if (event.shiftKey && document.activeElement === first) { event.preventDefault(); last.focus(); }
        else if (!event.shiftKey && document.activeElement === last) { event.preventDefault(); first.focus(); }
      }}>
      <h3 id="board-decision-title">Move {pendingDone.title} toward Done</h3>
      <p>Send this work for review, or close it now with a recorded reason. Closing now leaves unfinished tasks unfinished.</p>
      {pendingReadError ? <p role="alert" className="board-error">{pendingReadError}</p> : null}
      {writeError ? <p role="alert" className="board-error">{writeError}</p> : null}
      {pendingEvent ? <div role="status" className="board-pending"><p>A saved {pendingActionLabel(pendingEvent.action)} change still needs its event published before another decision.</p><button type="button" disabled={writing || !writer.recover} onClick={() => void retryPendingEvent()}>Retry event publication</button></div> : null}
      <div className="board-decision-actions">
        <button type="button" disabled={boardWriteBlocked || governedSupported !== true || pendingDone.status !== "in_progress"} onClick={() => void requestTransition(pendingDone, "readyForReview")}>Ready for review</button>
        {pendingDone.status !== "in_progress" ? <span className="board-muted">Start this work order before sending it to review.</span> : null}
        {governedSupported === false ? <span className="board-muted">Install a Dream Studio version with governed Board edits to send this work to review here.</span> : null}
      </div>
      {reasonedCloseSupported === false ? <p role="status">The installed Dream Studio does not yet support closing with a written reason. Update Dream Studio to enable this action.</p> : null}
      <label>Why close now? <textarea value={closeReason} disabled={reasonedCloseSupported !== true} onChange={(event) => setCloseReason(event.target.value)} placeholder="Your reason will be recorded in Dream Studio" /></label>
      <div className="board-decision-actions">
        <button type="button" disabled={boardWriteBlocked || reasonedCloseSupported !== true || !closeReason.trim()} onClick={() => void requestTransition(pendingDone, "closeWithReason")}>Close now with reason</button>
        <button type="button" disabled={writing} onClick={() => { setPendingDoneId(null); setWriteError(null); }}>Cancel</button>
      </div>
    </div></div> : null}
  </section>;
}
