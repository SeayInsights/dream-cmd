import type { TimelineRecord } from "../../api/types";

export function formatInstant(at: string): string {
  const date = new Date(at);
  return Number.isNaN(date.getTime()) ? at : new Intl.DateTimeFormat(undefined, { dateStyle: "medium", timeStyle: "short" }).format(date);
}

export function formatRecordTime(record: TimelineRecord): string {
  if (record.timePrecision === "day") {
    const date = new Date(`${record.at}T12:00:00`);
    return Number.isNaN(date.getTime()) ? record.at : new Intl.DateTimeFormat(undefined, { dateStyle: "medium" }).format(date);
  }
  return formatInstant(record.at);
}
