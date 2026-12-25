import { useMemo, useState } from "react";
import { CalendarClock, ChartGantt, ChevronLeft, ChevronRight, ScrollText, Workflow } from "lucide-react";
import type { TimelineQuery } from "../../api/types";
import { EventFlow } from "./EventFlow";
import { EventLog } from "./EventLog";
import { GanttView } from "./GanttView";
import { timelineRecordKey } from "./record";
import { RecordInspector } from "./RecordInspector";
import { formatInstant } from "./time";
import { useTimelineRecords, type TimelineReader } from "./useTimelineRecords";
import "./TimelineWorkspace.css";

type Range = "hour" | "day" | "week" | "month" | "all" | "custom";

const rangeMs: Record<"hour" | "day" | "week", number> = {
  hour: 60 * 60 * 1000,
  day: 24 * 60 * 60 * 1000,
  week: 7 * 24 * 60 * 60 * 1000
};

function localInput(time: number): string {
  const date = new Date(time);
  return new Date(time - date.getTimezoneOffset() * 60_000).toISOString().slice(0, 16);
}

function shift(time: number, range: Range, direction: number): number {
  if (range === "month") {
    const date = new Date(time);
    date.setDate(1);
    date.setMonth(date.getMonth() + direction);
    return date.getTime();
  }
  if (range === "hour" || range === "day" || range === "week") {
    return time + direction * rangeMs[range];
  }
  return time;
}

function windowFor(range: Range, anchor: number, customFrom: string, customTo: string) {
  if (range === "all") return { from: undefined, to: undefined, error: null };
  if (range === "custom") {
    const from = new Date(customFrom).getTime();
    const to = new Date(customTo).getTime();
    if (!Number.isFinite(from) || !Number.isFinite(to) || from >= to) {
      return { from: undefined, to: undefined, error: "Set From to a time before To. Both fields need a date and a time." };
    }
    return { from: new Date(from).toISOString(), to: new Date(to).toISOString(), error: null };
  }
  if (range === "month") {
    const from = new Date(anchor);
    from.setDate(1);
    from.setHours(0, 0, 0, 0);
    const to = new Date(from);
    to.setMonth(to.getMonth() + 1);
    return { from: from.toISOString(), to: to.toISOString(), error: null };
  }
  const half = rangeMs[range] / 2;
  return {
    from: new Date(anchor - half).toISOString(),
    to: new Date(anchor + half).toISOString(),
    error: null
  };
}

export function TimelineWorkspace({
  client,
  projectId,
  projectName,
  projects,
  onOpenProject,
  onOpenTasks
}: {
  client: TimelineReader;
  projectId: string | null;
  projectName?: string;
  projects?: { id: string; name: string }[];
  onOpenProject?: (projectId: string) => void;
  onOpenTasks?: (projectId: string) => void;
}) {
  const [scope, setScope] = useState<"project" | "all">("project");
  const [view, setView] = useState<"flow" | "log" | "gantt">("gantt");
  const [selectedKey, setSelectedKey] = useState<string | null>(null);
  const [range, setRange] = useState<Range>("week");
  const [anchor, setAnchor] = useState(() => Date.now());
  const [customFrom, setCustomFrom] = useState(() => localInput(Date.now() - rangeMs.day));
  const [customTo, setCustomTo] = useState(() => localInput(Date.now() + rangeMs.day));
  const window = useMemo(() => windowFor(range, anchor, customFrom, customTo), [range, anchor, customFrom, customTo]);
  const scopedProject = scope === "project" ? projectId ?? undefined : undefined;
  const query = useMemo<TimelineQuery | null>(() => window.error ? null : {
    projectId: scopedProject,
    from: window.from,
    to: window.to,
    limit: 100
  }, [scopedProject, window]);
  const { records, sources, nextCursor, loading, loadingMore, error, loadMore } = useTimelineRecords(client, query);
  const connected = sources.filter((source) => source.status === "available").length;
  const selected = records.find((record) => timelineRecordKey(record) === selectedKey) ?? null;
  const deployments = records.filter((record) => /deploy/i.test(record.recordType));
  const decisions = records.filter((record) => /decision|approval/i.test(record.recordType));

  return (
    <main className="timeline-workspace" aria-label="Timeline workspace">
      <aside className="timeline-filters">
      <header className="timeline-heading">
        <div>
          <h2>Filters</h2>
          <p>{projectName ?? "Recorded project"} · {records.length} source record{records.length === 1 ? "" : "s"}</p>
        </div>
        <div className="timeline-field">
          <label htmlFor="timeline-scope">Scope</label>
          <select id="timeline-scope" value={projectId ? scope : "all"} onChange={(event) => setScope(event.target.value as "project" | "all")}>
            <option value="project" disabled={!projectId}>{projectName ? `This project: ${projectName}` : "This project"}</option>
            <option value="all">All projects</option>
          </select>
        </div>
      </header>

      {!loading ? (
        <details className="timeline-sources">
          <summary>Source coverage: {connected} available, {sources.length - connected} unavailable</summary>
          <ul>
            {sources.map((source) => <li key={source.id}><strong>{source.id}</strong> · {source.status}. {source.note}</li>)}
          </ul>
        </details>
      ) : null}
      </aside>
      <div className="timeline-stage">
      <section className="timeline-controls" aria-label="Timeline range">
        <div className="timeline-field">
          <label htmlFor="timeline-range">Range</label>
          <select id="timeline-range" value={range} onChange={(event) => setRange(event.target.value as Range)}>
            <option value="hour">Hour</option>
            <option value="day">Day</option>
            <option value="week">Week</option>
            <option value="month">Month</option>
            <option value="all">All time</option>
            <option value="custom">Custom</option>
          </select>
        </div>
        <button type="button" className="icon-button" onClick={() => setAnchor((time) => shift(time, range, -1))} disabled={range === "all" || range === "custom"} aria-label="Previous time window" title={range === "all" ? "All time has no earlier window. Choose Hour, Day, Week, or Month to move." : range === "custom" ? "Custom uses From and To. Choose Hour, Day, Week, or Month to move by a window." : "Show the previous window"}><ChevronLeft size={15} aria-hidden="true" /></button>
        <button type="button" className="icon-button" onClick={() => setAnchor((time) => shift(time, range, 1))} disabled={range === "all" || range === "custom"} aria-label="Next time window" title={range === "all" ? "All time has no later window. Choose Hour, Day, Week, or Month to move." : range === "custom" ? "Custom uses From and To. Choose Hour, Day, Week, or Month to move by a window." : "Show the next window"}><ChevronRight size={15} aria-hidden="true" /></button>
        <button type="button" className="icon-button" onClick={() => setAnchor(Date.now())} disabled={range === "all" || range === "custom"} aria-label="Today" title={range === "all" || range === "custom" ? "Today recenters an hour, day, week, or month. Choose one of those ranges first." : "Center the window on now"}><CalendarClock size={15} aria-hidden="true" /></button>
        {range === "custom" ? (
          <div className="timeline-custom-range">
            <div className="timeline-field">
              <label htmlFor="timeline-from">From</label>
              <input id="timeline-from" type="datetime-local" value={customFrom} onChange={(event) => setCustomFrom(event.target.value)} />
            </div>
            <div className="timeline-field">
              <label htmlFor="timeline-to">To</label>
              <input id="timeline-to" type="datetime-local" value={customTo} onChange={(event) => setCustomTo(event.target.value)} />
            </div>
          </div>
        ) : null}
        {window.from && window.to ? (
          <span className="timeline-window-label">{formatInstant(window.from)} – {formatInstant(window.to)}</span>
        ) : null}
      </section>

      <section className="timeline-fact-lanes" aria-label="Recorded marks">
        <div>
          <h3>Deployments</h3>
          {deployments.length ? <ul>{deployments.map((record) => <li key={timelineRecordKey(record)}>{record.subjectTitle || record.recordType}</li>)}</ul> : <p>No deployments recorded in this window. A deployment appears when a record type includes “deploy”.</p>}
        </div>
        <div>
          <h3>Decisions</h3>
          {decisions.length ? <ul>{decisions.map((record) => <li key={timelineRecordKey(record)}>{record.subjectTitle || record.recordType}</li>)}</ul> : <p>No decisions recorded in this window. A decision appears when a record type includes “decision” or “approval”.</p>}
        </div>
      </section>

      {window.error ? <p className="timeline-error" role="alert">{window.error}</p> : null}
      {error ? <p className="timeline-error" role="alert">Timeline could not be read: {error}. Narrow the time range, then open the view again once Dream Studio is reachable.</p> : null}
      <div className="timeline-read-status" aria-live="polite">
        {loading ? "Loading source records…" : `${records.length} source record${records.length === 1 ? "" : "s"} in view`}
      </div>

      {records.length > 0 ? (
        <>
          <div className="timeline-view-tabs" role="group" aria-label="Timeline view">
            <button type="button" className="icon-button" aria-label="Event Flow" title="Event Flow" aria-pressed={view === "flow"} onClick={() => setView("flow")}><Workflow size={15} aria-hidden="true" /></button>
            <button type="button" className="icon-button" aria-label="Event Log" title="Event Log" aria-pressed={view === "log"} onClick={() => setView("log")}><ScrollText size={15} aria-hidden="true" /></button>
            <button type="button" className="icon-button" aria-label="Gantt" title="Gantt" aria-pressed={view === "gantt"} onClick={() => setView("gantt")}><ChartGantt size={15} aria-hidden="true" /></button>
          </div>
          <div className="timeline-investigation">
            {view === "flow" ? (
              <EventFlow records={records} from={window.from} to={window.to} selectedKey={selectedKey} onSelect={(record) => setSelectedKey(timelineRecordKey(record))} />
            ) : view === "gantt" ? (
              <GanttView records={records} from={window.from} to={window.to} selectedKey={selectedKey} onSelect={(record) => setSelectedKey(timelineRecordKey(record))} />
            ) : (
              <EventLog records={records} nextCursor={nextCursor} loadingMore={loadingMore} onLoadMore={loadMore} projects={projects} selectedKey={selectedKey} onSelect={(record) => setSelectedKey(timelineRecordKey(record))} />
            )}
            <RecordInspector
              record={selected}
              projects={projects}
              onOpenProject={onOpenProject ? (id) => { setScope("project"); onOpenProject(id); } : undefined}
              onOpenTasks={onOpenTasks ? (id) => { setScope("project"); onOpenTasks(id); } : undefined}
            />
          </div>
          {view !== "log" && nextCursor ? <button className="timeline-more" type="button" onClick={loadMore} disabled={loadingMore} title={loadingMore ? "Older records are still loading." : "Load the next page of older records"}>{loadingMore ? "Loading older records…" : "Load older records"}</button> : null}
        </>
      ) : !loading && !window.error && !error ? (
        <p className="timeline-empty">{connected === 0 ? "No live Timeline source is connected in this mode. Open the desktop app while Dream Studio is available." : "No source records match this scope and time range. Choose a wider range, or set Scope to All projects."}</p>
      ) : null}
      </div>
    </main>
  );
}
