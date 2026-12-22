import type { TimelineRecord } from "../../api/types";

export function timelineRecordKey(record: TimelineRecord): string {
  return `${record.source}:${record.id}`;
}

export function timelineRecordTime(record: TimelineRecord): number {
  if (record.timePrecision === "day") return new Date(`${record.at}T12:00:00`).getTime();
  return new Date(record.at).getTime();
}
