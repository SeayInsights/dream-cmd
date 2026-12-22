import type { TimelineRecord } from "../../api/types";
import { timelineRecordTime } from "./record";

export interface RecordedSpan {
  start: TimelineRecord;
  end: TimelineRecord;
}

/** Pair only recorded task lifecycle events already present in the loaded window. */
export function recordedSpans(records: TimelineRecord[]): RecordedSpan[] {
  const starts = new Map<string, TimelineRecord>();
  const spans: RecordedSpan[] = [];
  const ordered = records.filter((record) => record.temporalKind === "actual" && record.taskId && Number.isFinite(timelineRecordTime(record)))
    .sort((a, b) => timelineRecordTime(a) - timelineRecordTime(b) || a.id.localeCompare(b.id));
  for (const record of ordered) {
    const key = `${record.projectId ?? ""}:${record.taskId}`;
    if (record.recordType === "task.started") starts.set(key, record);
    if (record.recordType !== "task.completed") continue;
    const start = starts.get(key);
    if (start && timelineRecordTime(start) <= timelineRecordTime(record)) {
      spans.push({ start, end: record });
      starts.delete(key);
    }
  }
  return spans;
}
