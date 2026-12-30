import { useEffect, useMemo, useRef, useState, type CSSProperties } from "react";
import { RefreshCw } from "lucide-react";
import type { AgentsClient } from "../AgentsPanel/agents";
import { tauriAgentsClient } from "../AgentsPanel/tauriAgents";
import type { SessionsClient } from "../SessionsPanel/sessions";
import { tauriSessionsClient } from "../SessionsPanel/tauriSessions";
import { planWorkOrders } from "../TasksPanel/plan";
import { tauriWorkOrderGraphClient } from "../TasksPanel/tauriWorkOrders";
import { agentLine, agentsOnFolder, taskFinished, workIsComplete, type WorkingAgent } from "../TasksPanel/workProgress";
import { Button, IconButton, ResizeHandle, Select, Tabs } from "../../ui";
import type { GraphTask, GraphWorkOrder, WorkOrderGraph, WorkOrderGraphClient } from "../TasksPanel/workOrderGraph";
import { tauriBoardWriteClient, type BoardChangeAction, type BoardTransitionAction, type BoardWriteClient } from "./boardWrites";
import { dropOutcome, type Column } from "./dropRules";
import { ganttRows } from "./ganttRows";
import { MilestoneInspector } from "./MilestoneInspector";
import { WorkGantt } from "./WorkGantt";
import "./BoardWorkspace.css";

const columns: { id: Column; title: string }[] = [
  { id: "ready", title: "Ready" },
  { id: "progress", title: "In Progress" },
  { id: "review", title: "Review" },
  { id: "waiting", title: "Blocked" },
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
  projects?: { id: string; name: string }[];
  onSelectProject?: (id: string) => void;
  /** Cards on a board, or the same work drawn over time. Both open the same drill-down panel. */
  view?: "board" | "gantt";
  client?: WorkOrderGraphClient;
  writer?: BoardWriteClient;
  /** The open folder. Live sessions in it are the only agent link the app can draw. */
  folder?: string | null;
  sessionsClient?: SessionsClient;
  agentsClient?: AgentsClient;
  /** A work order the owner picked from search. The same id can be asked for again. */
  focusWork?: { id: string; nonce: number } | null;
}

/** Dream Studio's priorities, most urgent first. A work order with none is treated as normal. */
const PRIORITIES = ["blocker", "defect", "normal", "backlog"];

/** A milestone's Done column shows this many of its most recently closed work orders; the rest wait behind a button. */
const RECENT_DONE_PER_MILESTONE = 5;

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

function readSide(side: "left" | "right", fallback: number): number {
  try {
    const stored = Number(window.localStorage.getItem(`dream-command.board-${side}-width`));
    return Number.isFinite(stored) && stored > 0 ? stored : fallback;
  } catch {
    return fallback;
  }
}

export function BoardWorkspace({ projectId, projectName, view = "board", client = tauriWorkOrderGraphClient, writer = tauriBoardWriteClient, folder = null, sessionsClient, agentsClient, focusWork = null }: BoardWorkspaceProps) {
  const desktop = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
  const sessionsReader = sessionsClient ?? (desktop ? tauriSessionsClient : null);
  const agentsReader = agentsClient ?? (desktop ? tauriAgentsClient : null);
  const [result, setResult] = useState<{ projectId: string; graph: WorkOrderGraph } | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [reading, setReading] = useState(false);
  const [refreshKey, setRefreshKey] = useState(0);
  // The outline on the left and the details on the right can be dragged wider or narrower; the widths are kept.
  const [sides, setSides] = useState(() => ({ left: readSide("left", 212), right: readSide("right", 292) }));
  const resizeSide = (side: "left" | "right") => (width: number) => {
    setSides((held) => ({ ...held, [side]: width }));
    try { window.localStorage.setItem(`dream-command.board-${side}-width`, String(width)); } catch { /* the width lasts for this window */ }
  };
  const [milestoneId, setMilestoneId] = useState("");
  const [workType, setWorkType] = useState("");
  const [priority, setPriority] = useState("");
  const [query, setQuery] = useState("");
  const [selectedWorkId, setSelectedWorkId] = useState<string | null>(null);
  const [pulsed, setPulsed] = useState<string | null>(null);
  const [selectedTaskId, setSelectedTaskId] = useState<string | null>(null);
  const [subject, setSubject] = useState<"milestones" | "orders">("orders");
  const [selectedMilestoneId, setSelectedMilestoneId] = useState<string | null>(null);
  const [dragging, setDragging] = useState<string | null>(null);
  const [dropNote, setDropNote] = useState<string | null>(null);
  const [focusBlock, setFocusBlock] = useState(false);
  const blockInputRef = useRef<HTMLInputElement>(null);
  const [statusFilter, setStatusFilter] = useState<"" | Column>("");
  const [showOlder, setShowOlder] = useState(false);
  const [pendingDoneId, setPendingDoneId] = useState<string | null>(null);
  const [closeReason, setCloseReason] = useState("");
  const [writeError, setWriteError] = useState<string | null>(null);
  const [writing, setWriting] = useState(false);
  const [pendingEvent, setPendingEvent] = useState<{ action: string } | null>(null);
  const [checkingPending, setCheckingPending] = useState(false);
  const [pendingReadError, setPendingReadError] = useState<string | null>(null);
  const [reasonedCloseSupported, setReasonedCloseSupported] = useState<boolean | null>(writer.capabilities ? null : true);
  const [governedSupported, setGovernedSupported] = useState<boolean | null>(writer.capabilities ? null : Boolean(writer.change));
  const [activity, setActivity] = useState<{ folder: string; agents: WorkingAgent[] } | null>(null);
  const [orderDraft, setOrderDraft] = useState("");
  const [blockDraft, setBlockDraft] = useState("");
  const [dependencyDraft, setDependencyDraft] = useState("");
  const decisionRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    setMilestoneId("");
    setWorkType("");
    setSelectedWorkId(null);
    setSelectedMilestoneId(null);
    setSelectedTaskId(null);
    setPendingDoneId(null);
    setCloseReason("");
    setWriteError(null);
    setDropNote(null);
    setPendingEvent(null);
    setPendingReadError(null);
  }, [projectId]);

  useEffect(() => {
    if (!focusWork) return;
    setSelectedWorkId(focusWork.id);
    setSubject("orders");
    setQuery("");
    setStatusFilter("");
    setMilestoneId("");
    setWorkType("");
  }, [focusWork?.id, focusWork?.nonce]);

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

  useEffect(() => {
    if (!folder || !sessionsReader || !agentsReader) { setActivity(null); return; }
    let active = true;
    Promise.all([sessionsReader.list(), agentsReader.list(folder)]).then(([sessions, agents]) => {
      if (active) setActivity({ folder, agents: agentsOnFolder(sessions, agents, folder) });
    }, () => { if (active) setActivity({ folder, agents: [] }); });
    return () => { active = false; };
  }, [folder, sessionsReader, agentsReader, refreshKey]);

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
      if (priority && (work.priority || "normal") !== priority) return false;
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
    const olderDone = new Set<string>();
    for (const lane of lanes) {
      const closed = lane.work.filter((work) => work.status === "closed").sort((a, b) => (Date.parse(b.closedAt ?? b.updatedAt) || 0) - (Date.parse(a.closedAt ?? a.updatedAt) || 0));
      for (const work of closed.slice(RECENT_DONE_PER_MILESTONE)) olderDone.add(work.id);
    }
    return { all, tasksByWork, ready, lanes, cancelled, visibleCount: active.length, olderDone };
  }, [boardReady, graph, milestoneId, query, workType, priority]);

  const selectedWork = model?.all.find((work) => work.id === selectedWorkId) ?? null;

  useEffect(() => {
    setOrderDraft(selectedWork?.sequenceOrder?.toString() ?? "");
    setBlockDraft(selectedWork?.blockReason ?? "");
    setDependencyDraft("");
    setWriteError(null);
  }, [selectedWorkId, selectedWork?.sequenceOrder, selectedWork?.blockReason]);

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
  const selectedMilestone = graph?.milestones.find((item) => item.id === (selectedWork ? selectedWork.milestoneId : selectedMilestoneId)) ?? null;
  const workTypes = useMemo(() => {
    if (!graph) return [];
    const values = new Set<string>();
    for (const work of [...graph.workOrders, ...(graph.closedWorkOrders ?? []), ...(graph.cancelledWorkOrders ?? [])]) {
      if (work.workOrderType) values.add(work.workOrderType);
    }
    return [...values].sort();
  }, [graph]);
  const columnCount = (id: Column) => model?.lanes.reduce((sum, lane) => sum + lane.work.filter((work) => columnFor(work, model.ready) === id).length, 0) ?? 0;
  const inProgressCount = model?.all.filter((work) => work.status === "in_progress").length ?? 0;
  const heldWork = (work: GraphWorkOrder) => work.status === "in_progress" && !workIsComplete(model?.tasksByWork.get(work.id) ?? []);
  const workingLine = activity && activity.folder === folder ? agentLine(activity.agents, inProgressCount === 1) : null;

  const selectWork = (id: string) => { setSelectedWorkId(id); setSelectedTaskId(null); setSelectedMilestoneId(null); };
  const selectMilestone = (id: string) => { setSelectedMilestoneId(id); setSelectedWorkId(null); setSelectedTaskId(null); };
  useEffect(() => {
    if (!focusBlock) return;
    blockInputRef.current?.focus();
    setFocusBlock(false);
  }, [focusBlock, selectedWorkId]);
  const gantt = useMemo(() => model && graph ? ganttRows(graph.milestones.filter((item) => !milestoneId || item.id === milestoneId), model.lanes.flatMap((lane) => lane.work), subject, Date.now()) : null, [model, graph, milestoneId, subject]);
  const hiddenAsOlder = (work: GraphWorkOrder) => !showOlder && query.trim() === "" && work.id !== selectedWorkId && (model?.olderDone.has(work.id) ?? false);
  const shownInColumn = (work: GraphWorkOrder, column: Column) => columnFor(work, model?.ready ?? new Set()) === column && (statusFilter === "" || statusFilter === column) && !hiddenAsOlder(work);
  const pendingDone = model?.all.find((work) => work.id === pendingDoneId) ?? null;

  const requestTransition = async (work: GraphWorkOrder, action: BoardTransitionAction) => {
    if (projectId === null || boardWriteBlocked) return;
    if (action === "readyForReview" && heldWork(work)) return;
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

  const dropOn = (work: GraphWorkOrder, column: Column) => {
    if (!model) return;
    setDropNote(null);
    const outcome = dropOutcome(work, column, { governed: governedSupported === true, held: heldWork(work), column: columnFor(work, model.ready) });
    if (outcome.kind === "refused") setDropNote(`${work.title}: ${outcome.why}`);
    else if (outcome.kind === "done") openDoneDecision(work);
    else if (outcome.kind === "review") void requestTransition(work, "readyForReview");
    else if (outcome.kind === "unblock") void requestChange(work, "unblock");
    else if (outcome.kind === "block") { selectWork(work.id); setFocusBlock(true); setDropNote(`Write why ${work.title} is blocked in the panel on the right, then choose Block.`); }
  };

  const draggedWork = dragging && model ? model.all.find((item) => item.id === dragging) ?? null : null;
  const dropState = (column: Column): string => {
    if (!draggedWork || !model) return "";
    const kind = dropOutcome(draggedWork, column, { governed: governedSupported === true, held: heldWork(draggedWork), column: columnFor(draggedWork, model.ready) }).kind;
    return kind === "same" ? "" : kind === "refused" ? " is-refused" : " is-allowed";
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
    {projectId === null ? <p className="board-message">Select a project to see its work.</p> : null}
    {reading ? <p className="board-message" role="status">{graph ? "Refreshing board…" : "Reading board…"}</p> : null}
    {error ? <p className="board-message board-error" role="alert">{graph ? `Could not refresh: ${error}. Showing the last read.` : `Could not read the board: ${error}`}</p> : null}
    {graph && !boardReady ? <p className="board-message" role="status">This Dream Command runtime does not provide complete board data yet.</p> : null}
    {model && graph ? <div className={`board-body is-${view} is-subject-${subject}`} style={{ "--board-left": `${sides.left}px`, "--board-right": `${sides.right}px` } as CSSProperties}>
      <aside className="board-context" aria-label="Board filters">
        <h2>Context</h2>
        <div className="board-filter-list">
          <span className="board-filter-row is-current"><span>All work orders</span><em className="board-count">{model.visibleCount} work orders · {model.cancelled.length} cancelled</em></span>
        </div>
        <h3>Milestone outline</h3>
        <div className="board-outline">
          <button type="button" aria-pressed={milestoneId === ""} onClick={() => setMilestoneId("")}>All milestones</button>
          {graph.milestones.map((milestone) => <button type="button" key={milestone.id} aria-pressed={milestoneId === milestone.id} onClick={() => setMilestoneId(milestone.id)}>{milestone.title}</button>)}
        </div>
      </aside>
      <ResizeHandle className="board-handle" label="Resize the outline" value={sides.left} min={160} max={420} onChange={resizeSide("left")} />
      <div className="board-stage">
        <div className="board-toolbar">
          <Tabs label="Show" items={[{ id: "orders", label: "Work orders" }, { id: "milestones", label: "Milestones" }]} value={subject} onChange={(id) => setSubject(id as "orders" | "milestones")} />
          <label className="board-search">Find work
            <input type="search" value={query} onChange={(event) => setQuery(event.target.value)} placeholder="Search work orders, tasks, or ID..." />
          </label>
          {view === "board" && subject === "orders" ? <label>Status <Select aria-label="Status" value={statusFilter} onChange={(event) => setStatusFilter(event.target.value as "" | Column)}>
            <option value="">All statuses</option>
            {columns.map((column) => <option key={column.id} value={column.id}>{column.title}</option>)}
          </Select></label> : null}
          <label>Priority <Select aria-label="Priority" value={priority} onChange={(event) => setPriority(event.target.value)}>
            <option value="">All priorities</option>
            {PRIORITIES.map((level) => <option key={level} value={level}>{level}</option>)}
          </Select></label>
          <label>Type <Select aria-label="Type" value={workType} onChange={(event) => setWorkType(event.target.value)}>
            <option value="">All types</option>
            {workTypes.map((type) => <option key={type} value={type}>{type}</option>)}
          </Select></label>
          {view === "board" && subject === "orders" && model.olderDone.size > 0 ? <Button aria-pressed={showOlder} onClick={() => setShowOlder((on) => !on)}>{showOlder ? "Hide older done work" : `Show ${model.olderDone.size} older done`}</Button> : null}
          <IconButton label="Refresh" hint={reading ? "The board is still loading." : "Read the board again"} onClick={() => setRefreshKey((value) => value + 1)} disabled={projectId === null || reading}><RefreshCw size={15} aria-hidden="true" /></IconButton>
        </div>
        {dropNote ? <p className="board-drop-note" role="status">{dropNote}<Button onClick={() => setDropNote(null)}>Dismiss</Button></p> : null}
        {view === "gantt" ? <div className="board-scroller" tabIndex={0} aria-label="Work over time">
          {gantt ? <WorkGantt rows={gantt.rows} undated={gantt.undated} from={gantt.from} to={gantt.to}
            isSelected={(row) => row.kind === "milestone" ? !selectedWork && row.id === selectedMilestone?.id : row.id === selectedWorkId}
            onSelect={(row) => row.kind === "milestone" ? selectMilestone(row.id) : selectWork(row.id)} /> : null}
        </div> : subject === "milestones" ? <div className="board-scroller" tabIndex={0} aria-label="Milestones">
          <ul className="board-milestones">{model.lanes.filter((lane) => lane.id).map((lane) => {
            const closed = lane.work.filter((work) => work.status === "closed").length;
            const percent = lane.work.length ? Math.round((closed / lane.work.length) * 100) : 0;
            return <li key={lane.id}><button type="button" className="board-milestone-card" aria-pressed={!selectedWork && lane.id === selectedMilestone?.id} onClick={() => selectMilestone(lane.id)}>
              <strong>{lane.title}</strong>
              <span className="board-work-meta">{lane.status || "No status"} · {closed} of {lane.work.length} work orders closed</span>
              <span className="board-progress" role="img" aria-label={`${percent}% closed`}><span style={{ width: `${percent}%` }} /></span>
            </button></li>;
          })}</ul>
          {model.lanes.every((lane) => !lane.id) ? <p className="board-message">No milestones match this filter.</p> : null}
        </div> : <div className="board-scroller" tabIndex={0} aria-label="Milestone status board">
          <div className="board-column-heads" aria-hidden="true">{columns.map((column) => <span key={column.id}>{column.title} ({columnCount(column.id)})</span>)}</div>
          {model.lanes.map((lane) => {
            const closed = lane.work.filter((work) => work.status === "closed").length;
            const ratio = lane.work.length ? Math.round((closed / lane.work.length) * 100) : 0;
            return <section className="board-lane" key={lane.id || "unassigned"} aria-label={`Milestone ${lane.title}`}>
              <h3>{lane.id ? <button type="button" className="board-lane-title" aria-pressed={!selectedWork && lane.id === selectedMilestone?.id} onClick={() => selectMilestone(lane.id)}>{lane.title}</button> : <span>{lane.title}</span>}<small>{closed} / {lane.work.length} ({ratio}%){lane.status ? ` · ${lane.status}` : ""}</small></h3>
              <div className="board-lane-columns">
                {columns.map((column) => <div className={`board-cell${dropState(column.id)}`} key={column.id} aria-label={`${lane.title}: ${column.title}`}
                  onDragOver={(event) => event.preventDefault()}
                  onDrop={(event) => {
                    event.preventDefault();
                    setDragging(null);
                    const work = model.all.find((item) => item.id === event.dataTransfer.getData("text/plain"));
                    if (work) dropOn(work, column.id);
                  }}>
                  {lane.work.filter((work) => shownInColumn(work, column.id)).map((work) => {
                    const workTasks = model.tasksByWork.get(work.id) ?? [];
                    const taskLine = workTasks.length ? `${completedTasks(workTasks)}/${workTasks.length}` : "0/0";
                    const held = heldWork(work);
                    return <button type="button" className={["board-work-row", held ? "is-held" : "", pulsed === work.id ? "is-pulse" : ""].filter(Boolean).join(" ")} key={work.id} data-status={work.status} aria-pressed={work.id === selectedWorkId}
                      draggable={work.status !== "closed" && work.status !== "cancelled" && !held} onDragStart={(event) => { if (!held) { event.dataTransfer.setData("text/plain", work.id); setDragging(work.id); } }} onDragEnd={() => setDragging(null)}
                      onAnimationEnd={() => setPulsed((current) => current === work.id ? null : current)}
                      onClick={() => { selectWork(work.id); setPulsed(work.id); }}>
                      <span className="board-work-top"><span className="board-work-type">{work.workOrderType || "work"}</span>{work.priority && work.priority !== "normal" ? <span className={`board-work-priority is-${work.priority}`}>{work.priority}</span> : null}<span className="board-work-id">{work.id.slice(0, 8)}</span></span>
                      <strong>{work.title}</strong>
                      {workTasks.length ? <span className="board-progress" role="img" aria-label={`${completedTasks(workTasks)} of ${workTasks.length} tasks done`}><span style={{ width: `${Math.round((completedTasks(workTasks) / workTasks.length) * 100)}%` }} /></span> : null}
                      <span className="board-work-meta">{work.status} · {taskLine}</span>
                      {work.status === "blocked" && work.blockReason ? <span className="board-flag">Blocked: {work.blockReason}</span> : null}
                      {work.status === "in_progress" ? <span className="board-agent">{workingLine ?? (activity ? "No agent is editing this folder." : "Agent is not recorded on a work order.")}</span> : null}
                      {held ? <span className="board-held">Held until every task is finished</span> : null}
                    </button>;
                  })}
                </div>)}
              </div>
              {lane.cancelled.length > 0 ? <details className="board-cancelled">
                <summary>Cancelled work orders ({lane.cancelled.length})</summary>
                <div className="board-cancelled-list">{lane.cancelled.map((work) => <button type="button" key={work.id} aria-pressed={work.id === selectedWorkId} onClick={() => selectWork(work.id)}><span>{work.id.slice(0, 8)}</span><strong>{work.title}</strong><small>cancelled</small></button>)}</div>
              </details> : null}
            </section>;
          })}
          {model.lanes.length === 0 ? <p className="board-message">No milestones match this filter.</p> : null}
        </div>}
      </div>
      <ResizeHandle className="board-handle" label="Resize the details" value={sides.right} min={220} max={560} onChange={resizeSide("right")} reverse />
      <aside className="board-inspector" aria-label="Board details">
        {selectedWork ? <>
          <div className="board-inspector-head">
            <nav className="board-breadcrumb" aria-label="Where you are">
              {selectedMilestone ? <button type="button" onClick={() => selectMilestone(selectedMilestone.id)}>{selectedMilestone.title}</button> : <span>No milestone</span>}
              <span aria-hidden="true"> › </span>
              {selectedTask ? <button type="button" onClick={() => setSelectedTaskId(null)}>{selectedWork.id.slice(0, 8)}</button> : <span>{selectedWork.id.slice(0, 8)}</span>}
              {selectedTask ? <><span aria-hidden="true"> › </span><span>{selectedTask.id.slice(0, 8)}</span></> : null}
            </nav>
            <h3>{selectedTask?.title ?? selectedWork.title}</h3>
            <span className="board-status">{selectedTask?.status ?? selectedWork.status}</span>
          </div>
          <dl>
            <div><dt>Project</dt><dd>{projectName ?? "Selected project"}</dd></div>
            <div><dt>Owner / Agent</dt><dd>{selectedWork.status === "in_progress" ? (workingLine ?? (activity ? "No agent is editing this folder." : "Not recorded on a work order.")) : "Not recorded"}</dd></div>
            <div><dt>Updated</dt><dd>{selectedWork.updatedAt || "Not recorded"}</dd></div>
            <div><dt>Work order</dt><dd>{selectedWork.id}</dd></div>
            <div><dt>Type</dt><dd>{selectedWork.workOrderType || "Unspecified"}</dd></div>
          </dl>
          <h4>Linked tasks <span>{completedTasks(selectedTasks)}/{selectedTasks.length}</span></h4>
          {selectedTasks.length ? <ol className="board-task-list">{selectedTasks.map((task) => <li key={task.id}><button type="button" aria-pressed={task.id === selectedTaskId} onClick={() => setSelectedTaskId(task.id)}><span aria-hidden="true">{task.status === "complete" || task.status === "done" ? "✓" : "○"}</span><span>{task.title}<small>{task.status}</small></span><em>{task.status === "complete" || task.status === "done" ? "1/1" : "0/1"}</em></button></li>)}</ol> : <p className="board-muted">No tasks recorded for this work order.</p>}
          <h4>Blockers & dependencies</h4>
          {selectedWork.blockReason ? <p className="board-relation">Blocked by {selectedWork.blockReason}</p> : null}
          {selectedWork.dependsOn.length ? <p className="board-relation">Depends on {selectedWork.dependsOn.map((id) => graph.referenced.find((item) => item.id === id)?.title ?? model.all.find((item) => item.id === id)?.title ?? id.slice(0, 8)).join(", ")}</p> : null}
          {!selectedWork.blockReason && selectedWork.dependsOn.length === 0 ? <p className="board-muted">None recorded.</p> : null}
          {selectedWork.status !== "closed" && selectedWork.status !== "cancelled" ? <Button onClick={() => openDoneDecision(selectedWork)}>Move toward Done…</Button> : null}
          {pendingReadError && !pendingDone ? <p role="alert" className="board-error">{pendingReadError}</p> : null}
          {writeError && !pendingDone ? <p role="alert" className="board-error">{writeError}</p> : null}
          {pendingEvent ? <div role="status" className="board-pending"><p>Dream Studio saved this {pendingActionLabel(pendingEvent.action)} change, but its event is still pending publication. Retry it before making another edit.</p><Button disabled={writing || !writer.recover} onClick={() => void retryPendingEvent()}>Retry event publication</Button></div> : null}
          {selectedWork.status !== "closed" && selectedWork.status !== "cancelled" && selectedWork.status !== "deleted" ? <section className="board-edit" aria-label="Edit work order">
            <h4>Edit work order</h4>
            {governedSupported === false ? <p className="board-muted">Install a Dream Studio version with governed Board edits to change order, blockers and dependencies here.</p> : null}
            <form onSubmit={(event) => { event.preventDefault(); void requestChange(selectedWork, "setOrder", orderDraft); }}>
              <label>Board order <input type="number" step="1" value={orderDraft} disabled={governedSupported !== true || boardWriteBlocked} onChange={(event) => setOrderDraft(event.target.value)} /></label>
              <Button type="submit" disabled={governedSupported !== true || boardWriteBlocked || !/^-?\d+$/.test(orderDraft)} variant="primary">Save order</Button>
            </form>
            {selectedWork.status === "blocked" ? <Button disabled={governedSupported !== true || boardWriteBlocked} onClick={() => void requestChange(selectedWork, "unblock")}>Unblock</Button> : <form onSubmit={(event) => { event.preventDefault(); void requestChange(selectedWork, "block", blockDraft.trim()); }}>
              <label>Block reason <input ref={blockInputRef} value={blockDraft} disabled={governedSupported !== true || boardWriteBlocked} onChange={(event) => setBlockDraft(event.target.value)} /></label>
              <Button type="submit" disabled={governedSupported !== true || boardWriteBlocked || !blockDraft.trim()} variant="primary">Block</Button>
            </form>}
            <form onSubmit={(event) => { event.preventDefault(); void requestChange(selectedWork, "addDep", dependencyDraft); }}>
              <label>Depends on <Select value={dependencyDraft} disabled={governedSupported !== true || boardWriteBlocked} onChange={(event) => setDependencyDraft(event.target.value)}>
                <option value="">Select work order</option>
                {model.all.filter((item) => item.id !== selectedWork.id && !selectedWork.dependsOn.includes(item.id)).map((item) => <option key={item.id} value={item.id}>{item.title}</option>)}
              </Select></label>
              <Button type="submit" disabled={governedSupported !== true || boardWriteBlocked || !dependencyDraft} variant="primary">Add dependency</Button>
            </form>
            {selectedWork.dependsOn.map((id) => <div className="board-dependency" key={id}><span>{model.all.find((item) => item.id === id)?.title ?? id.slice(0, 8)}</span><Button disabled={governedSupported !== true || boardWriteBlocked} onClick={() => void requestChange(selectedWork, "removeDep", id)}>Remove</Button></div>)}
          </section> : null}
        </> : selectedMilestone ? <MilestoneInspector milestone={selectedMilestone} work={model.all.filter((item) => item.milestoneId === selectedMilestone.id)} onSelectWork={selectWork} />
          : <p className="board-muted">Choose a milestone or a work order to see what is inside it.</p>}
      </aside>
    </div> : null}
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
      {pendingEvent ? <div role="status" className="board-pending"><p>A saved {pendingActionLabel(pendingEvent.action)} change still needs its event published before another decision.</p><Button disabled={writing || !writer.recover} onClick={() => void retryPendingEvent()}>Retry event publication</Button></div> : null}
      <div className="board-decision-actions">
        <Button disabled={boardWriteBlocked || governedSupported !== true || pendingDone.status !== "in_progress" || heldWork(pendingDone)} onClick={() => void requestTransition(pendingDone, "readyForReview")}>Ready for review</Button>
        {pendingDone.status !== "in_progress" ? <span className="board-muted">Start this work order before sending it to review.</span> : heldWork(pendingDone) ? <span className="board-muted">This stays in progress until every task on it is finished.</span> : null}
        {governedSupported === false ? <span className="board-muted">Install a Dream Studio version with governed Board edits to send this work to review here.</span> : null}
      </div>
      {reasonedCloseSupported === false ? <p role="status">The installed Dream Studio does not yet support closing with a written reason. Update Dream Studio to enable this action.</p> : null}
      <label>Why close now? <textarea value={closeReason} disabled={reasonedCloseSupported !== true} onChange={(event) => setCloseReason(event.target.value)} placeholder="Your reason will be recorded in Dream Studio" /></label>
      <div className="board-decision-actions">
        <Button disabled={boardWriteBlocked || reasonedCloseSupported !== true || !closeReason.trim()} onClick={() => void requestTransition(pendingDone, "closeWithReason")}>Close now with reason</Button>
        <Button disabled={writing} onClick={() => { setPendingDoneId(null); setWriteError(null); }}>Cancel</Button>
      </div>
    </div></div> : null}
  </section>;
}
