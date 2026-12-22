import { useEffect, useMemo, useRef, useState } from "react";
import type { TimelineRecord } from "../../api/types";
import { timelineRecordKey, timelineRecordTime } from "./record";
import { formatRecordTime } from "./time";

const MAX_PLOTTED = 240;
const LABEL_WIDTH = 210;
const AXIS_HEIGHT = 58;
const ROW_HEIGHT = 66;

interface Lane {
  key: string;
  label: string;
  project: string | null;
  count: number;
  rank: number;
}

function laneFor(record: TimelineRecord): Omit<Lane, "count"> {
  const project = record.projectId;
  if (record.taskId) return { key: `task:${record.taskId}`, label: record.subjectTitle ?? `Task ${record.taskId}`, project, rank: 3 };
  if (record.workOrderId) return { key: `work-order:${record.workOrderId}`, label: record.subjectTitle ?? `Work order ${record.workOrderId}`, project, rank: 2 };
  if (record.milestoneId) return { key: `milestone:${record.milestoneId}`, label: record.subjectTitle ?? `Milestone ${record.milestoneId}`, project, rank: 1 };
  if (project) return { key: `project:${project}`, label: record.subjectTitle ?? `Project ${project}`, project, rank: 0 };
  return { key: "unlinked", label: "Unlinked source events", project: null, rank: 4 };
}

export function EventFlow({
  records,
  from,
  to,
  selectedKey,
  onSelect
}: {
  records: TimelineRecord[];
  from?: string;
  to?: string;
  selectedKey: string | null;
  onSelect: (record: TimelineRecord) => void;
}) {
  const [zoom, setZoom] = useState(1);
  const [now, setNow] = useState(() => Date.now());
  const scrollRef = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const timer = window.setInterval(() => setNow(Date.now()), 60_000);
    return () => window.clearInterval(timer);
  }, []);

  const chart = useMemo(() => {
    const plotted = records.slice(0, MAX_PLOTTED).filter((record) => Number.isFinite(timelineRecordTime(record)));
    const lanesByKey = new Map<string, Lane>();
    for (const record of plotted) {
      const lane = laneFor(record);
      const held = lanesByKey.get(lane.key);
      lanesByKey.set(lane.key, { ...lane, count: (held?.count ?? 0) + 1 });
    }
    const lanes = [...lanesByKey.values()].sort((a, b) => a.rank - b.rank || a.label.localeCompare(b.label));
    const laneIndexes = new Map(lanes.map((lane, index) => [lane.key, index]));
    const times = plotted.map(timelineRecordTime);
    const earliest = Math.min(...times);
    const latest = Math.max(...times);
    const padding = Number.isFinite(latest - earliest) && latest > earliest ? (latest - earliest) * 0.05 : 30 * 60_000;
    const start = from ? Date.parse(from) : earliest - padding;
    const end = to ? Date.parse(to) : latest + padding;
    const span = Math.max(1, end - start);
    const width = 900 * zoom;
    const x = (time: number) => Math.max(12, Math.min(width - 12, ((time - start) / span) * width));
    const point = (record: TimelineRecord) => ({
      x: LABEL_WIDTH + x(timelineRecordTime(record)),
      y: AXIS_HEIGHT + (laneIndexes.get(laneFor(record).key) ?? 0) * ROW_HEIGHT + ROW_HEIGHT / 2
    });
    const correlated = new Map<string, TimelineRecord[]>();
    for (const record of plotted) {
      if (!record.correlationId) continue;
      const group = correlated.get(record.correlationId) ?? [];
      group.push(record);
      correlated.set(record.correlationId, group);
    }
    const links: { from: TimelineRecord; to: TimelineRecord }[] = [];
    for (const group of correlated.values()) {
      group.sort((a, b) => timelineRecordTime(a) - timelineRecordTime(b));
      for (let index = 1; index < group.length; index++) links.push({ from: group[index - 1], to: group[index] });
    }
    return { plotted, lanes, start, end, width, point, x, links };
  }, [records, from, to, zoom]);

  const height = AXIS_HEIGHT + chart.lanes.length * ROW_HEIGHT;
  const nowInside = now >= chart.start && now < chart.end;
  const omitted = records.length - chart.plotted.length;
  useEffect(() => {
    const scroller = scrollRef.current;
    if (!scroller || !chart.plotted.length) return;
    const focus = timelineRecordTime(chart.plotted[0]);
    scroller.scrollLeft = Math.max(0, LABEL_WIDTH + chart.x(focus) - scroller.clientWidth * 0.65);
  }, [chart, zoom]);

  return (
    <section className="timeline-flow" aria-label="Event Flow">
      <div className="timeline-flow-heading">
        <div>
          <h3>Event Flow</h3>
          <p>{chart.plotted.length} plotted records across {chart.lanes.length} source-linked lanes · {chart.links.length} shared-correlation links</p>
        </div>
        <div className="timeline-flow-zoom">
          <label htmlFor="timeline-flow-zoom">Zoom</label>
          <input id="timeline-flow-zoom" type="range" min="1" max="4" step="1" value={zoom} onChange={(event) => setZoom(Number(event.target.value))} />
          <output htmlFor="timeline-flow-zoom">{zoom}×</output>
        </div>
      </div>
      <p className="timeline-flow-note">Each marker is one source record. Lines join records with the same correlation ID; they do not assert causality. Scroll the chart to investigate time and lanes.</p>
      {omitted > 0 ? <p className="timeline-flow-note">{omitted} loaded record{omitted === 1 ? " is" : "s are"} outside this bounded plot or lack a usable time. Use Event Log to inspect them.</p> : null}
      <div className="timeline-flow-legend" aria-label="Event Flow legend">
        <span><i className="timeline-flow-legend-actual" aria-hidden="true" /> Actual event</span>
        <span><i className="timeline-flow-legend-planned" aria-hidden="true" /> Planned calendar marker</span>
        <span><i className="timeline-flow-legend-link" aria-hidden="true" /> Shared correlation</span>
      </div>
      {chart.plotted.length > 0 ? (
        <div className="timeline-flow-scroll" role="region" aria-label="Event Flow chart; scroll horizontally and vertically" tabIndex={0} ref={scrollRef}>
          <div className="timeline-flow-canvas" style={{ width: LABEL_WIDTH + chart.width, height }}>
            <div className="timeline-flow-axis-label">Source-linked lane</div>
            {Array.from({ length: 5 }, (_, index) => {
              const position = chart.width * index / 4;
              const at = chart.start + (chart.end - chart.start) * index / 4;
              return (
                <div className="timeline-flow-tick" style={{ left: LABEL_WIDTH + position }} key={index}>
                  <time dateTime={new Date(at).toISOString()}>{new Intl.DateTimeFormat(undefined, { month: "short", day: "numeric", hour: "numeric", minute: "2-digit" }).format(at)}</time>
                </div>
              );
            })}
            {chart.lanes.map((lane, index) => (
              <div className="timeline-flow-lane" style={{ top: AXIS_HEIGHT + index * ROW_HEIGHT }} key={lane.key}>
                <div className="timeline-flow-lane-label"><strong>{lane.label}</strong><small>{lane.project ? `Project ${lane.project} · ` : ""}{lane.count} record{lane.count === 1 ? "" : "s"}</small></div>
              </div>
            ))}
            <svg className="timeline-flow-links" width={LABEL_WIDTH + chart.width} height={height} viewBox={`0 0 ${LABEL_WIDTH + chart.width} ${height}`} aria-hidden="true">
              {chart.links.map((link, index) => {
                const a = chart.point(link.from);
                const b = chart.point(link.to);
                const bend = (a.x + b.x) / 2;
                return <path key={`${timelineRecordKey(link.from)}:${timelineRecordKey(link.to)}:${index}`} d={`M ${a.x} ${a.y} C ${bend} ${a.y}, ${bend} ${b.y}, ${b.x} ${b.y}`} />;
              })}
            </svg>
            {nowInside ? <div className="timeline-flow-now" style={{ left: LABEL_WIDTH + chart.x(now) }}><span>Now</span></div> : null}
            {chart.plotted.map((record) => {
              const position = chart.point(record);
              return (
                <button
                  key={timelineRecordKey(record)}
                  type="button"
                  className={`timeline-flow-node timeline-flow-node-${record.temporalKind}`}
                  style={{ left: position.x, top: position.y }}
                  onClick={() => onSelect(record)}
                  aria-label={`Inspect ${record.recordType} at ${formatRecordTime(record)}${record.subjectTitle ? `: ${record.subjectTitle}` : ""}`}
                  aria-pressed={selectedKey === timelineRecordKey(record)}
                  aria-controls="timeline-record-details"
                  title={`${record.recordType} · ${record.sourceId}`}
                />
              );
            })}
          </div>
        </div>
      ) : <p className="timeline-empty">No source records have plot-ready times. Use Event Log for the full loaded set.</p>}
    </section>
  );
}
