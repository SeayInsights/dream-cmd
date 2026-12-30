import type { GraphMilestone, GraphWorkOrder } from "../TasksPanel/workOrderGraph";

export interface GanttRow {
  id: string;
  kind: "milestone" | "work";
  label: string;
  status: string;
  start: number;
  end: number;
  /** False once the work is closed or cancelled; open bars run to now. */
  open: boolean;
  /** Indent under its milestone. */
  nested: boolean;
}

function time(value: string): number | null {
  const parsed = Date.parse(value);
  return Number.isFinite(parsed) ? parsed : null;
}

/**
 * One bar per work order from when it was created to its last update, or to now while it is open. Dream Studio stores no planned dates,
 * so these bars show what happened, not a schedule. A milestone bar spans its work. Work with no readable date is left out and counted.
 */
export function ganttRows(milestones: GraphMilestone[], work: GraphWorkOrder[], subject: "milestones" | "orders", now: number): { rows: GanttRow[]; undated: number; from: number; to: number } {
  const dated: { item: GraphWorkOrder; start: number; end: number; open: boolean }[] = [];
  let undated = 0;
  for (const item of work) {
    const start = time(item.createdAt);
    if (start === null) { undated += 1; continue; }
    const open = item.status !== "closed" && item.status !== "cancelled";
    const last = time(item.updatedAt);
    dated.push({ item, start, end: Math.max(start, open ? now : last ?? start), open });
  }
  const rows: GanttRow[] = [];
  const known = new Set(milestones.map((milestone) => milestone.id));
  const groups: { id: string; title: string; status: string; members: typeof dated }[] = milestones.map((milestone) => ({ id: milestone.id, title: milestone.title, status: milestone.status, members: dated.filter((entry) => entry.item.milestoneId === milestone.id) }));
  const loose = dated.filter((entry) => !known.has(entry.item.milestoneId));
  if (loose.length > 0) groups.push({ id: "", title: "No milestone", status: "", members: loose });
  for (const group of groups) {
    if (group.members.length === 0) continue;
    rows.push({ id: group.id, kind: "milestone", label: group.title, status: group.status, start: Math.min(...group.members.map((m) => m.start)), end: Math.max(...group.members.map((m) => m.end)), open: group.members.some((m) => m.open), nested: false });
    if (subject === "orders") for (const member of group.members.sort((a, b) => a.start - b.start)) rows.push({ id: member.item.id, kind: "work", label: member.item.title, status: member.item.status, start: member.start, end: member.end, open: member.open, nested: true });
  }
  const from = rows.length ? Math.min(...rows.map((row) => row.start)) : now;
  const to = rows.length ? Math.max(...rows.map((row) => row.end), from + 1) : now + 1;
  return { rows, undated, from, to };
}
