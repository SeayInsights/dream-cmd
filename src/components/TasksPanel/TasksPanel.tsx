import { useEffect, useMemo, useState } from "react";
import "./TasksPanel.css";
import { planWorkOrders, type PlannedRow, type Wait } from "./plan";
import { tauriWorkOrderGraphClient } from "./tauriWorkOrders";
import { workIsComplete } from "./workProgress";
import type { GraphTask, WorkOrderGraph, WorkOrderGraphClient } from "./workOrderGraph";
import { Button } from "../../ui";

export interface TasksPanelProps {
  /** The project whose work orders to list, or null when there is none. */
  projectId: string | null;
  projectName?: string;
  /** Defaults to the Rust command. Tests pass a stand-in. */
  client?: WorkOrderGraphClient;
}

// Words for what a work order waits on. Only what Dream Studio stored is named: its status, its title, whether it is in
// another project, or that no work order is behind the id.
function describe(wait: Wait): string {
  const short = wait.id.slice(0, 8);
  switch (wait.kind) {
    case "missing":
      return `not found: ${short}`;
    case "self":
      return "itself";
    case "cancelled":
    case "deleted":
      return `${wait.title ?? short} (${wait.kind})`;
    case "other-project":
      return `${wait.title ?? short} (${wait.status}, in another project)`;
    default:
      return `${wait.title ?? short} (${wait.status})`;
  }
}

/** "created 120, in_progress 42": the open work orders by status as stored, the most first, then by name. */
function byStatus(counts: Record<string, number>): string {
  return Object.entries(counts)
    .sort((a, b) => b[1] - a[1] || (a[0] < b[0] ? -1 : 1))
    .map(([status, n]) => `${status} ${n}`)
    .join(", ");
}

function Row({ row, tasks }: { row: PlannedRow; tasks: GraphTask[] }) {
  const unmet = row.waitingOn.filter((w) => !w.satisfied);
  const met = row.waitingOn.length - unmet.length;
  return (
    <li className="tp-row" data-work-order={row.id}>
      <div className="tp-main">
        <span className="tp-title">{row.title}</span>
        <span className={`tp-status tp-status-${row.status}`}>{row.status}</span>
      </div>
      <div className="tp-meta">
        {row.milestoneTitle !== null ? <span>{row.milestoneTitle}</span> : null}
        {row.workOrderType !== "" ? <span>{row.workOrderType}</span> : null}
        {row.sequenceOrder !== null ? <span>seq {row.sequenceOrder}</span> : null}
      </div>
      {row.inCycle ? <div className="tp-flag">Dependency loop</div> : null}
      {row.behindCycle ? <div className="tp-flag">Behind a dependency loop</div> : null}
      {row.ready ? (
        <div className="tp-wait tp-ready">Ready to start{met > 0 ? ` · ${met} met` : ""}</div>
      ) : unmet.length > 0 ? (
        <div className="tp-wait">
          Waits on: {unmet.map(describe).join(", ")}
          {met > 0 ? ` · ${met} met` : ""}
        </div>
      ) : null}
      {row.blockReason ? <div className="tp-reason">Blocked: {row.blockReason}</div> : null}
      {row.status === "in_progress" && !workIsComplete(tasks) ? <div className="tp-held">Held until every task is finished</div> : null}
    </li>
  );
}

/**
 * One project's open work orders in dependency order, each with its status as stored and what it waits on. Everything
 * shown is what Dream Studio returned; a read that fails says why, and keeps the last list, marked out of date.
 */
export function TasksPanel({ projectId, projectName, client = tauriWorkOrderGraphClient }: TasksPanelProps) {
  const [result, setResult] = useState<{ projectId: string; graph: WorkOrderGraph } | null>(null);
  const [failure, setFailure] = useState<{ projectId: string; message: string } | null>(null);
  const [reading, setReading] = useState(false);
  const [tick, setTick] = useState(0);

  useEffect(() => {
    if (projectId === null) return;
    let alive = true;
    setReading(true);
    client.graph(projectId).then(
      (graph) => {
        if (!alive) return;
        setResult({ projectId, graph });
        setFailure(null);
        setReading(false);
      },
      (error: unknown) => {
        if (!alive) return;
        setFailure({ projectId, message: error instanceof Error ? error.message : String(error) });
        setReading(false);
      }
    );
    return () => {
      alive = false;
    };
  }, [projectId, client, tick]);

  // Anything read for another project is not this project's, even in the moment before the state is replaced.
  const graph = result !== null && result.projectId === projectId ? result.graph : null;
  const failed = failure !== null && failure.projectId === projectId ? failure.message : null;
  const plan = useMemo(() => (graph === null ? null : planWorkOrders(graph)), [graph]);

  const heading = (
    <div className="tp-head">
      <h2>{projectName ? `Work orders · ${projectName}` : "Work orders"}</h2>
      {projectId !== null ? (
        <Button onClick={() => setTick((n) => n + 1)} disabled={reading}>
          Refresh
        </Button>
      ) : null}
    </div>
  );

  if (projectId === null) {
    return (
      <section className="tasks-panel" aria-label="Work orders">
        {heading}
        <p className="tp-quiet">No project selected.</p>
      </section>
    );
  }

  return (
    <section className="tasks-panel" aria-label="Work orders">
      {heading}
      {reading ? (
        <p className="tp-quiet" role="status" aria-label="Reading">
          {graph === null ? "Reading work orders…" : "Refreshing…"}
        </p>
      ) : null}
      {failed !== null ? (
        <p className="tp-error" role="alert">
          {graph === null ? `Could not read the work orders: ${failed}` : `Could not refresh: ${failed}. The list below is out of date.`}
        </p>
      ) : null}
      {plan !== null ? (
        <>
          <p className="tp-summary" role="status" aria-label="Summary">
            {plan.summary.open} open · {plan.summary.ready} ready to start · {plan.summary.waiting} waiting
            {plan.summary.inCycle > 0 ? ` · ${plan.summary.inCycle} in a dependency loop` : ""}
            {Object.keys(plan.summary.byStatus).length > 0 ? ` · by status: ${byStatus(plan.summary.byStatus)}` : ""}
            {plan.summary.notListed.length > 0 ? ` · not listed: ${plan.summary.notListed.map((c) => `${c.count} ${c.status}`).join(", ")}` : ""}
          </p>
          {plan.rows.length === 0 ? (
            <p className="tp-quiet">No open work orders for this project.</p>
          ) : (
            <ol className="tp-list" aria-label="Open work orders">
              {plan.rows.map((row) => (
                <Row key={row.id} row={row} tasks={(graph?.tasks ?? []).filter((task) => task.workOrderId === row.id)} />
              ))}
            </ol>
          )}
        </>
      ) : null}
    </section>
  );
}
