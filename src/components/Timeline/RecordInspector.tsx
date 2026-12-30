import type { TimelineRecord } from "../../api/types";
import { formatRecordTime } from "./time";
import { Button } from "../../ui";

export interface TimelineProjectLink {
  id: string;
  name: string;
}

function Detail({ label, value }: { label: string; value: string | null }) {
  return <><dt>{label}</dt><dd>{value ?? "Not recorded"}</dd></>;
}

export function RecordInspector({
  record,
  projects = [],
  onOpenProject,
  onOpenTasks
}: {
  record: TimelineRecord | null;
  projects?: TimelineProjectLink[];
  onOpenProject?: (projectId: string) => void;
  onOpenTasks?: (projectId: string) => void;
}) {
  const linkedProject = record ? projects.find((project) => project.id === record.projectId) : null;
  return (
    <aside className="timeline-inspector" id="timeline-record-details" aria-label="Timeline record details" aria-live="polite">
      {record ? (
        <>
          <div className="timeline-inspector-heading">
            <span className={`timeline-kind timeline-kind-${record.temporalKind}`}>{record.temporalKind}</span>
            <h3>{record.subjectTitle ?? record.recordType}</h3>
            <p>Source facts and current links</p>
          </div>
          <dl>
            <Detail label="Event type" value={record.recordType} />
            <Detail label="Occurred or due" value={`${formatRecordTime(record)}${record.timePrecision === "day" ? " (calendar day)" : ""}`} />
            <Detail label="Ingested" value={record.ingestedAt} />
            <Detail label="Source" value={record.source} />
            <Detail label="Source ID" value={record.sourceId} />
            <Detail label="Project ID" value={record.projectId} />
            <Detail label="Milestone ID" value={record.milestoneId} />
            <Detail label="Work order ID" value={record.workOrderId} />
            <Detail label="Task ID" value={record.taskId} />
            <Detail label="Correlation ID" value={record.correlationId} />
          </dl>
          {record.subjectTitle ? <p className="timeline-inspector-note">The title is the current source label and may have changed since this record.</p> : null}
          {linkedProject ? (
            <div className="timeline-inspector-actions">
              {onOpenProject ? <Button onClick={() => onOpenProject(linkedProject.id)}>Open project: {linkedProject.name}</Button> : null}
              {onOpenTasks && record.workOrderId ? <Button onClick={() => onOpenTasks(linkedProject.id)}>Open project work orders</Button> : null}
            </div>
          ) : null}
        </>
      ) : <p>Select a record to inspect its source and links. Raw event payloads remain with their source.</p>}
    </aside>
  );
}
