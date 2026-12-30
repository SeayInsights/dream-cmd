import { useMemo, useState } from "react";
import type { TimelineQuery, TimelineRecord } from "../../api/types";
import { timelineRecordKey } from "./record";
import type { TimelineProjectLink } from "./RecordInspector";
import { formatRecordTime } from "./time";
import { ExportButton } from "../../shell/ExportButton";
import { Button, Select } from "../../ui";

function searchable(record: TimelineRecord): string {
  return [
    record.id,
    record.source,
    record.sourceId,
    record.recordType,
    record.subjectTitle,
    record.projectId,
    record.milestoneId,
    record.workOrderId,
    record.taskId,
    record.correlationId
  ].filter(Boolean).join(" ").toLocaleLowerCase();
}

export function EventLog({
  records,
  nextCursor,
  loadingMore,
  onLoadMore,
  projects = [],
  selectedKey,
  onSelect
}: {
  records: TimelineRecord[];
  nextCursor: TimelineQuery["cursor"] | null;
  loadingMore: boolean;
  onLoadMore: () => void;
  projects?: TimelineProjectLink[];
  selectedKey: string | null;
  onSelect: (record: TimelineRecord) => void;
}) {
  const [search, setSearch] = useState("");
  const [kind, setKind] = useState<"all" | "actual" | "planned">("all");
  const [type, setType] = useState("all");
  const [task, setTask] = useState("");
  const [visibleCount, setVisibleCount] = useState(200);
  const types = useMemo(() => [...new Set(records.map((record) => record.recordType))].sort(), [records]);
  const matches = useMemo(() => {
    const term = search.trim().toLocaleLowerCase();
    const taskTerm = task.trim().toLocaleLowerCase();
    return records.filter((record) =>
      (kind === "all" || record.temporalKind === kind)
      && (type === "all" || record.recordType === type)
      && (!taskTerm || record.taskId?.toLocaleLowerCase().includes(taskTerm))
      && (!term || searchable(record).includes(term))
    );
  }, [records, search, kind, type, task]);
  const visible = matches.slice(0, visibleCount);
  return (
      <section className="timeline-log" aria-label="Source event log">
        <div className="timeline-log-heading">
          <h3>Event Log</h3>
          <p>Filters search loaded records. Load older pages to investigate further back.</p>
          <ExportButton
            filename={`timeline-${new Date().toISOString().slice(0, 10)}.csv`}
            disabled={matches.length === 0}
            label="Export records"
            rows={() => [
              ["when", "kind", "record type", "title", "project", "source id", "task id"],
              ...matches.map((r) => [r.at, r.temporalKind, r.recordType, r.subjectTitle ?? "", projects.find((p) => p.id === r.projectId)?.name ?? r.projectId ?? "", r.sourceId, r.taskId ?? ""])
            ]}
          />
        </div>
        <div className="timeline-log-controls">
          <label htmlFor="timeline-search">Search loaded records</label>
          <input id="timeline-search" type="search" value={search} onChange={(event) => { setSearch(event.target.value); setVisibleCount(200); }} />
          <label htmlFor="timeline-kind">Kind</label>
          <Select id="timeline-kind" value={kind} onChange={(event) => { setKind(event.target.value as typeof kind); setVisibleCount(200); }}>
            <option value="all">All kinds</option>
            <option value="actual">Actual</option>
            <option value="planned">Planned</option>
          </Select>
          <label htmlFor="timeline-type">Type</label>
          <Select id="timeline-type" value={type} onChange={(event) => { setType(event.target.value); setVisibleCount(200); }}>
            <option value="all">All types</option>
            {types.map((name) => <option value={name} key={name}>{name}</option>)}
          </Select>
          <label htmlFor="timeline-task">Task ID</label>
          <input id="timeline-task" value={task} onChange={(event) => { setTask(event.target.value); setVisibleCount(200); }} />
        </div>
        <p className="timeline-filter-note">Project and time filters read from the source.</p>
        {records.length > 0 ? (
          <div className="timeline-table-scroll" role="region" aria-label="Event Log table; scroll horizontally and vertically" tabIndex={0}>
            <table>
              <caption className="sr-only">Loaded Timeline records, newest first</caption>
              <thead><tr><th scope="col">When</th><th scope="col">Kind</th><th scope="col">Record</th><th scope="col">Project</th><th scope="col">Source</th></tr></thead>
              <tbody>
                {visible.map((record) => (
                  <tr key={timelineRecordKey(record)} className={timelineRecordKey(record) === selectedKey ? "is-selected" : undefined}>
                    <td><time dateTime={record.at}>{formatRecordTime(record)}</time>{record.timePrecision === "day" ? <small>Calendar day</small> : null}</td>
                    <td><span className={`timeline-kind timeline-kind-${record.temporalKind}`}>{record.temporalKind}</span></td>
                    <td>
                      <button type="button" className="timeline-record-button" onClick={() => onSelect(record)} aria-expanded={timelineRecordKey(record) === selectedKey} aria-controls="timeline-record-details">
                        {record.subjectTitle ?? record.recordType}
                      </button>
                      <small>{record.recordType}</small>
                    </td>
                    <td>{projects.find((project) => project.id === record.projectId)?.name ?? record.projectId ?? "Unlinked"}</td>
                    <td><strong><abbr title={record.sourceId} aria-label={record.sourceId}>{record.sourceId.slice(0, 8)}{record.sourceId.length > 8 ? "…" : ""}</abbr></strong><small>{record.source === "dream_studio.business_milestones" ? "Milestone" : "Canonical event"}</small></td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        ) : null}
        {records.length > 0 && matches.length === 0 ? <p className="timeline-empty">No loaded records match these filters.</p> : null}
        {matches.length > visible.length ? <Button className="timeline-more" onClick={() => setVisibleCount((count) => count + 200)}>Show more loaded matches</Button> : null}
        {nextCursor ? <Button className="timeline-more" onClick={onLoadMore} disabled={loadingMore}>{loadingMore ? "Loading older records…" : "Load older records"}</Button> : null}
      </section>
  );
}
