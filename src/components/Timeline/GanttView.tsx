import { useEffect, useMemo, useRef, useState } from "react";
import type { TimelineRecord } from "../../api/types";
import { recordedSpans } from "./ganttModel";
import { timelineRecordKey, timelineRecordTime } from "./record";
import { formatRecordTime } from "./time";

const MAX_RECORDS = 200;
const LABEL_WIDTH = 168;
const AXIS_HEIGHT = 28;

const LANE_ORDER = ["milestones", "agents", "tasks", "files", "decisions", "approvals", "deployments"] as const;
const LANE_LABEL: Record<(typeof LANE_ORDER)[number], string> = {
  milestones: "Milestones",
  agents: "Agents",
  tasks: "Tasks",
  files: "Files",
  decisions: "Decisions",
  approvals: "Approvals",
  deployments: "Deployments",
};

function laneId(record: TimelineRecord): (typeof LANE_ORDER)[number] {
  const type = record.recordType.toLowerCase();
  if (type.includes("deploy")) return "deployments";
  if (type.includes("approv")) return "approvals";
  if (type.includes("decision")) return "decisions";
  if (type.includes("file")) return "files";
  if (type.includes("agent") && !record.milestoneId && !type.includes("milestone")) return "agents";
  if (record.milestoneId || type.includes("milestone")) return "milestones";
  return "tasks";
}

function laneLabel(record: TimelineRecord): string {
  if (record.subjectTitle) return record.subjectTitle;
  if (record.taskId) return `Task ${record.taskId}`;
  if (record.workOrderId) return `Work order ${record.workOrderId}`;
  if (record.milestoneId) return `Milestone ${record.milestoneId}`;
  return record.projectId ? `Project ${record.projectId}` : "Unlinked events";
}

export function GanttView({ records, from, to, selectedKey, onSelect }: {
  records: TimelineRecord[];
  from?: string;
  to?: string;
  selectedKey: string | null;
  onSelect: (record: TimelineRecord) => void;
}) {
  const [zoom, setZoom] = useState(1);
  const [now, setNow] = useState(() => Date.now());
  const [rowHeight, setRowHeight] = useState(36);
  const scrollRef = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const timer = window.setInterval(() => setNow(Date.now()), 60_000);
    return () => window.clearInterval(timer);
  }, []);
  const chart = useMemo(() => {
    const plotted = records.slice(0, MAX_RECORDS).filter((record) => Number.isFinite(timelineRecordTime(record)));
    const lanes = LANE_ORDER.map((id) => ({ key: id, label: LANE_LABEL[id], count: plotted.filter((record) => laneId(record) === id).length })).filter((lane) => lane.count > 0);
    const laneIndex = new Map(lanes.map((lane, index) => [lane.key, index]));
    const times = plotted.map(timelineRecordTime);
    const earliest = times.length ? Math.min(...times) : Date.now();
    const latest = times.length ? Math.max(...times) : earliest;
    const padding = latest > earliest ? (latest - earliest) * 0.05 : 30 * 60_000;
    const start = from ? Date.parse(from) : earliest - padding;
    const end = to ? Date.parse(to) : latest + padding;
    const width = 900 * zoom;
    const span = Math.max(1, end - start);
    const x = (time: number) => Math.max(10, Math.min(width - 10, (time - start) / span * width));
    return { plotted, lanes, laneIndex, start, end, width, x, spans: recordedSpans(plotted) };
  }, [records, from, to, zoom]);
  const height = AXIS_HEIGHT + chart.lanes.length * rowHeight;
  const omitted = records.length - chart.plotted.length;
  useEffect(() => {
    const el = scrollRef.current;
    if (!el || typeof ResizeObserver === "undefined") return;
    const measure = () => {
      const next = Math.max(32, Math.floor((el.clientHeight - AXIS_HEIGHT) / Math.max(1, chart.lanes.length)));
      setRowHeight((current) => (current === next ? current : next));
    };
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(el);
    return () => observer.disconnect();
  }, [chart.plotted.length, chart.lanes.length]);
  useEffect(() => {
    const scroller = scrollRef.current;
    if (!scroller || !chart.plotted.length) return;
    const focus = chart.plotted[0] ? timelineRecordTime(chart.plotted[0]) : now;
    scroller.scrollLeft = Math.max(0, LABEL_WIDTH + chart.x(focus) - scroller.clientWidth * 0.65);
  }, [chart, zoom]);

  return (
    <section className="timeline-gantt" aria-label="Gantt view">
      <div className="timeline-flow-heading">
        <div><h3>Recorded execution</h3><p>{chart.spans.length} verified span{chart.spans.length === 1 ? "" : "s"} · {chart.plotted.length} source markers{chart.lanes.length ? ` · ${chart.lanes.map((lane) => `${lane.label} ${lane.count}`).join(", ")}` : ""}</p></div>
        <div className="timeline-flow-zoom"><label htmlFor="timeline-gantt-zoom">Zoom</label><input id="timeline-gantt-zoom" type="range" min="1" max="16" step="1" value={zoom} onChange={(event) => setZoom(Number(event.target.value))} /><output htmlFor="timeline-gantt-zoom">{zoom}×</output></div>
      </div>
      <p className="timeline-flow-note">Bars connect a loaded task.started record to its next task.completed record for the same task. They show elapsed execution, not planned duration. Markers show other recorded events and date-only due markers. Click a bar or marker to read that record.</p>
      {chart.plotted.length && chart.lanes.length < LANE_ORDER.length ? <p className="timeline-flow-note">Lanes with no records in this window stay off the chart: {LANE_ORDER.filter((id) => !chart.lanes.some((lane) => lane.key === id)).map((id) => LANE_LABEL[id]).join(", ")}.</p> : null}
      {omitted > 0 ? <p className="timeline-flow-note">{omitted} loaded record{omitted === 1 ? " is" : "s are"} outside this bounded plot or lack a usable time. Use Event Log to inspect them.</p> : null}
      {chart.plotted.length ? (
        <div className="timeline-flow-scroll" role="region" aria-label="Gantt chart; scroll horizontally and vertically" tabIndex={0} ref={scrollRef}>
          <div className="timeline-gantt-canvas" style={{ width: LABEL_WIDTH + chart.width, height }}>
            <div className="timeline-flow-axis-label">Source-linked lane</div>
            {Array.from({ length: 5 }, (_, index) => {
              const at = chart.start + (chart.end - chart.start) * index / 4;
              return <div className="timeline-flow-tick" style={{ left: LABEL_WIDTH + chart.width * index / 4 }} key={index}><time dateTime={new Date(at).toISOString()}>{new Intl.DateTimeFormat(undefined, { month: "short", day: "numeric" }).format(at)}</time></div>;
            })}
            {chart.lanes.map((lane, index) => <div className="timeline-gantt-lane" style={{ top: AXIS_HEIGHT + index * rowHeight, height: rowHeight }} key={lane.key}><strong>{lane.label}<small>{lane.count}</small></strong></div>)}
            {now >= chart.start && now < chart.end ? <div className="timeline-flow-now" style={{ left: LABEL_WIDTH + chart.x(now) }}><span>Now</span></div> : null}
            {chart.spans.map(({ start, end }) => {
              const left = LABEL_WIDTH + chart.x(timelineRecordTime(start));
              const right = LABEL_WIDTH + chart.x(timelineRecordTime(end));
              const top = AXIS_HEIGHT + (chart.laneIndex.get(laneId(start)) ?? 0) * rowHeight + Math.max(4, (rowHeight - 18) / 2);
              return <button key={`${timelineRecordKey(start)}:${timelineRecordKey(end)}`} type="button" className="timeline-gantt-span" style={{ left, top, width: Math.max(4, right - left) }} onClick={() => onSelect(end)} aria-label={`Inspect recorded span for ${laneLabel(start)}, ${formatRecordTime(start)} to ${formatRecordTime(end)}`} aria-pressed={selectedKey === timelineRecordKey(end)} aria-controls="timeline-record-details" title={`${start.recordType} → ${end.recordType}`} />;
            })}
            {chart.plotted.map((record) => <button key={timelineRecordKey(record)} type="button" className={`timeline-gantt-marker timeline-gantt-marker-${record.temporalKind}`} style={{ left: LABEL_WIDTH + chart.x(timelineRecordTime(record)), top: AXIS_HEIGHT + (chart.laneIndex.get(laneId(record)) ?? 0) * rowHeight + rowHeight / 2 }} onClick={() => onSelect(record)} aria-label={`Inspect ${record.recordType} at ${formatRecordTime(record)}${record.subjectTitle ? `: ${record.subjectTitle}` : ""}`} aria-pressed={selectedKey === timelineRecordKey(record)} aria-controls="timeline-record-details" title={`${record.recordType} · ${record.sourceId}`} />)}
          </div>
        </div>
      ) : <p className="timeline-empty">No source records have plot-ready times. Widen the time range, or open Event Log for the full loaded set.</p>}
    </section>
  );
}
