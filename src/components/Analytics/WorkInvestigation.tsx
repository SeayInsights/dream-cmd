import { useEffect, useState } from "react";
import type { AnalyticsReader, AnalyticsWorkResponse, AnalyticsWorkSelection } from "../../api/analytics";
import { Button } from "../../ui";

interface LoadedWork {
  selection: AnalyticsWorkSelection;
  data: AnalyticsWorkResponse;
}

function label(title: string, status: string, count?: number, unit?: string) {
  const readableStatus = status ? status.replaceAll("_", " ") : "unknown";
  return <><strong>{title}</strong>{" "}<span>{readableStatus}{count === undefined ? "" : ` · ${count} ${unit}${count === 1 ? "" : "s"}`}</span></>;
}

export function WorkInvestigation({ reader, projectId, days, revision, active }: {
  reader: AnalyticsReader | null;
  projectId: string | null;
  days: number;
  revision: number;
  active: boolean;
}) {
  const [selection, setSelection] = useState<AnalyticsWorkSelection | null>(null);
  const [loaded, setLoaded] = useState<LoadedWork | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [tries, setTries] = useState(0);
  const [loading, setLoading] = useState(false);
  const current: AnalyticsWorkSelection | null = projectId ? selection?.projectId === projectId
    ? { ...selection, days }
    : { projectId, days, milestoneId: null, workOrderId: null, taskId: null } : null;

  useEffect(() => {
    if (projectId && selection?.projectId !== projectId) {
      setSelection({ projectId, days, milestoneId: null, workOrderId: null, taskId: null });
      setLoaded(null);
    }
  }, [projectId, selection?.projectId, days]);

  useEffect(() => {
    if (!active || !current || !reader?.readWork) return;
    let live = true;
    setLoading(true);
    setError(null);
    reader.readWork(current).then((data) => {
      if (live) setLoaded({ selection: current, data });
    }).catch((reason) => {
      if (live) {
        setLoaded(null);
        setError(reason instanceof Error ? reason.message : String(reason));
      }
    }).finally(() => {
      if (live) setLoading(false);
    });
    return () => { live = false; };
  }, [reader, active, current?.projectId, current?.days, current?.milestoneId, current?.workOrderId, current?.taskId, revision, tries]);

  const projectData = loaded?.data.projectId === projectId ? loaded.data : null;
  const milestones = projectData?.milestones ?? [];
  const workOrders = loaded?.selection.milestoneId === current?.milestoneId ? projectData?.workOrders ?? [] : [];
  const tasks = loaded?.selection.workOrderId === current?.workOrderId ? projectData?.tasks ?? [] : [];
  const sameSelection = loaded?.selection.milestoneId === current?.milestoneId
    && loaded?.selection.workOrderId === current?.workOrderId
    && loaded?.selection.taskId === current?.taskId
    && loaded?.selection.days === days;
  const attribution = sameSelection ? projectData?.attribution : null;
  const selectedTitle = current?.taskId ? tasks.find((task) => task.id === current.taskId)?.title
    : current?.workOrderId ? workOrders.find((order) => order.id === current.workOrderId)?.title
      : milestones.find((milestone) => milestone.id === current?.milestoneId)?.title;

  return (
    <section className="analytics-investigation" aria-labelledby="analytics-investigation-title">
      <div className="analytics-section-heading"><h3 id="analytics-investigation-title">Investigate work</h3><span>Dream Studio milestones → work orders → tasks</span></div>
      {!active && projectId ? <p className="analytics-empty">Choose This project in Scope to investigate its milestones and tasks.</p> : null}
      {!projectId ? <p className="analytics-empty">Choose a project to inspect its work hierarchy.</p> : null}
      {active && projectId && !reader?.readWork ? <p className="analytics-empty">This source has no Dream Studio work reader.</p> : null}
      {loading ? <p role="status" className="analytics-work-status">Reading project work…</p> : null}
      {error ? <div role="alert" className="analytics-notice">Project work could not be read: {error}. Choose Show milestones, or pick the milestone again once the project is reachable.
        <Button onClick={() => setTries((count) => count + 1)}>Retry</Button>
        {projectId && current?.milestoneId ? <Button onClick={() => setSelection({ projectId, days, milestoneId: null, workOrderId: null, taskId: null })}>Show milestones</Button> : null}
      </div> : null}
      {active && projectId && reader?.readWork ? (
        <div className="analytics-work-grid">
          <div className="analytics-work-column" role="group" aria-label="Milestones">
            <h4>Milestones</h4>
            {milestones.map((milestone) => <button key={milestone.id} type="button" aria-pressed={current?.milestoneId === milestone.id}
              onClick={() => setSelection({ projectId, days, milestoneId: milestone.id, workOrderId: null, taskId: null })}>
              {label(milestone.title, milestone.status, milestone.workOrderCount, "work order")}
            </button>)}
            {projectData && milestones.length === 0 ? <p>No milestones registered.</p> : null}
            {projectData?.milestonesTruncated ? <p>Showing the first 500 milestones.</p> : null}
          </div>
          <div className="analytics-work-column" role="group" aria-label="Work orders">
            <h4>Work orders</h4>
            {!current?.milestoneId ? <p>Choose a milestone.</p> : null}
            {workOrders.map((order) => <button key={order.id} type="button" aria-pressed={current?.workOrderId === order.id}
              onClick={() => setSelection({ projectId, days, milestoneId: current!.milestoneId, workOrderId: order.id, taskId: null })}>
              {label(order.title, order.status, order.taskCount, "task")}
            </button>)}
            {current?.milestoneId && !loading && sameSelection && workOrders.length === 0 ? <p>No work orders in this milestone.</p> : null}
            {projectData?.workOrdersTruncated ? <p>Showing the first 500 work orders.</p> : null}
          </div>
          <div className="analytics-work-column" role="group" aria-label="Tasks">
            <h4>Tasks</h4>
            {!current?.workOrderId ? <p>Choose a work order.</p> : null}
            {tasks.map((task) => <button key={task.id} type="button" aria-pressed={current?.taskId === task.id}
              onClick={() => setSelection({ projectId, days, milestoneId: current!.milestoneId, workOrderId: current!.workOrderId, taskId: task.id })}>
              {label(task.title, task.status)}
            </button>)}
            {current?.workOrderId && !loading && sameSelection && tasks.length === 0 ? <p>No tasks in this work order.</p> : null}
            {projectData?.tasksTruncated ? <p>Showing the first 500 tasks.</p> : null}
          </div>
          <div className="analytics-work-detail" aria-live="polite">
            <h4>{selectedTitle ?? "Select work to inspect"}</h4>
            {attribution ? <>
              <dl>
                <div><dt>Recorded execution events</dt><dd>{attribution.executionEventCount.toLocaleString()}</dd></div>
                <div><dt>Usage records</dt><dd>{attribution.usageRecordCount.toLocaleString()}</dd></div>
                <div><dt>Token measurements</dt><dd>{attribution.tokenRecordCount.toLocaleString()}</dd></div>
                <div><dt>Cost measurements</dt><dd>{attribution.costRecordCount.toLocaleString()}</dd></div>
              </dl>
              {attribution.tokensByVisibility.length ? <div className="analytics-work-tokens"><strong>Measured tokens by visibility</strong>
                {attribution.tokensByVisibility.map((bucket) => <span key={bucket.label}>{bucket.label}: {bucket.count.toLocaleString()}</span>)}
              </div> : null}
              {attribution.usageRecordCount === 0 ? <p>No linked usage records in this range. Missing records do not mean zero usage.</p> : null}
              <p className="analytics-card-note">Linked {attribution.executionSource} and {attribution.usageSource} records in the selected range. Cost amounts remain in the provenance table below.</p>
            </> : <p>Choose a milestone, work order, or task to inspect its recorded activity.</p>}
          </div>
        </div>
      ) : null}
    </section>
  );
}
