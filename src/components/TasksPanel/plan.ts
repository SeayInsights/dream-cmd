import type { GraphWorkOrder, StatusCount, WorkOrderGraph } from "./workOrderGraph";

// Turns the graph Dream Studio returned into the rows the task list shows. It orders and flags; it invents nothing:
// every status, title and reason is as stored, and only `closed` counts as a dependency being met (Dream Studio's
// own rule: a work order waits for what it depends on to close). A loop or a missing dependency is shown, never hidden.
// The order is Dream Studio's own queue order where it has one (core/projects/queries.py, the next-work-order query):
// milestone order, then sequence, then when the work order was created, with the id last so it is the same every time.
// That is Dream Studio's order up to ties: its query has no key after created_at, so work orders identical in all three come
// back there in storage order. That order could be read (rowid) but Dream Studio does not state it as a key, so this read does
// not take it; the id is this list's stand-in, and nothing claims more.

export type WaitKind = "open" | "closed" | "cancelled" | "deleted" | "other-project" | "missing" | "self" | "other";

export interface Wait {
  id: string;
  /** Null when no work order exists behind the id. */
  title: string | null;
  status: string | null;
  kind: WaitKind;
  satisfied: boolean;
}

export interface PlannedRow {
  id: string;
  title: string;
  status: string;
  workOrderType: string;
  milestoneTitle: string | null;
  sequenceOrder: number | null;
  blockReason: string | null;
  updatedAt: string;
  /** Everything it depends on, met or not. */
  waitingOn: Wait[];
  unsatisfied: number;
  /**
   * Ready to start: Dream Studio's own definition of the next work order, status `created` with every dependency closed.
   * A work order already under way, or blocked, is not "ready": its status says where it is.
   */
  ready: boolean;
  /** On a dependency loop (including one that points at itself): no order can put it after what it waits on. */
  inCycle: boolean;
  /** Not on a loop itself, but waits, directly or not, on one. */
  behindCycle: boolean;
}

export interface Summary {
  open: number;
  ready: number;
  waiting: number;
  inCycle: number;
  byStatus: Record<string, number>;
  /** The project's work orders that are not listed, by status, with none that are open and none counted zero. */
  notListed: StatusCount[];
}

export interface Plan {
  rows: PlannedRow[];
  summary: Summary;
}

const OPEN = new Set(["created", "in_progress", "blocked", "in_review", "pushed", "ci_issues"]);

export function planWorkOrders(graph: WorkOrderGraph): Plan {
  const milestoneIndex = new Map(graph.milestones.map((m) => [m.id, m.orderIndex]));
  const milestoneTitle = new Map(graph.milestones.map((m) => [m.id, m.title]));
  const listed = new Map(graph.workOrders.map((w) => [w.id, w]));
  const referenced = new Map(graph.referenced.map((r) => [r.id, r]));

  const compare = (a: GraphWorkOrder, b: GraphWorkOrder): number => {
    const ma = milestoneIndex.get(a.milestoneId) ?? Infinity;
    const mb = milestoneIndex.get(b.milestoneId) ?? Infinity;
    if (ma !== mb) return ma < mb ? -1 : 1;
    const sa = a.sequenceOrder ?? Infinity;
    const sb = b.sequenceOrder ?? Infinity;
    if (sa !== sb) return sa < sb ? -1 : 1;
    // as text, as Dream Studio's SQL compares it; no time sorts first
    if (a.createdAt !== b.createdAt) return a.createdAt < b.createdAt ? -1 : 1;
    return a.id < b.id ? -1 : a.id > b.id ? 1 : 0;
  };

  // The dependencies that decide the order: those on another open work order in the list, not on itself.
  const inList = (w: GraphWorkOrder) => w.dependsOn.filter((d) => d !== w.id && listed.has(d));

  const placed = new Set<string>();
  const order: GraphWorkOrder[] = [];
  const cycleMembers = new Set<string>();
  let remaining = [...graph.workOrders].sort(compare);

  while (remaining.length > 0) {
    // the first, in the usual order, whose open dependencies are all placed (a self-dependency never is)
    const next = remaining.find((w) => !w.dependsOn.includes(w.id) && inList(w).every((d) => placed.has(d)));
    if (next) {
      placed.add(next.id);
      order.push(next);
      remaining = remaining.filter((w) => w !== next);
      continue;
    }
    // Stuck: what is left waits, directly or not, on a loop. Place the work orders ON a loop as a block, in the usual
    // order, and carry on with the ones that were stuck behind it.
    const left = new Set(remaining.map((w) => w.id));
    const onLoop = remaining.filter((w) => reaches(w.id, w.id, listed, left));
    for (const w of onLoop) cycleMembers.add(w.id);
    for (const w of onLoop) {
      placed.add(w.id);
      order.push(w);
    }
    remaining = remaining.filter((w) => !cycleMembers.has(w.id));
  }

  const behind = new Set<string>();
  for (const w of order) {
    if (cycleMembers.has(w.id)) continue;
    if (inList(w).some((d) => cycleMembers.has(d) || behind.has(d))) behind.add(w.id);
  }

  const rows: PlannedRow[] = order.map((w) => {
    const waitingOn = w.dependsOn.map((id): Wait => {
      if (id === w.id) return { id, title: w.title, status: w.status, kind: "self", satisfied: false };
      const open = listed.get(id);
      if (open) return { id, title: open.title, status: open.status, kind: "open", satisfied: false };
      const other = referenced.get(id);
      if (!other || !other.exists) return { id, title: null, status: null, kind: "missing", satisfied: false };
      const kind: WaitKind =
        other.status === "closed" ? "closed" : other.status === "cancelled" ? "cancelled" : other.status === "deleted" ? "deleted" : !other.sameProject ? "other-project" : "other";
      return { id, title: other.title, status: other.status, kind, satisfied: other.status === "closed" };
    });
    const unsatisfied = waitingOn.filter((x) => !x.satisfied).length;
    const inCycle = cycleMembers.has(w.id);
    return {
      id: w.id,
      title: w.title,
      status: w.status,
      workOrderType: w.workOrderType,
      milestoneTitle: milestoneTitle.get(w.milestoneId) ?? null,
      sequenceOrder: w.sequenceOrder,
      blockReason: w.blockReason,
      updatedAt: w.updatedAt,
      waitingOn,
      unsatisfied,
      ready: w.status === "created" && unsatisfied === 0,
      inCycle,
      behindCycle: behind.has(w.id)
    };
  });

  const byStatus: Record<string, number> = {};
  for (const r of rows) byStatus[r.status] = (byStatus[r.status] ?? 0) + 1;

  return {
    rows,
    summary: {
      open: rows.length,
      ready: rows.filter((r) => r.ready).length,
      waiting: rows.filter((r) => r.unsatisfied > 0).length,
      inCycle: rows.filter((r) => r.inCycle).length,
      byStatus,
      notListed: graph.countsByStatus.filter((c) => !OPEN.has(c.status) && c.count > 0)
    }
  };
}

/** Whether `target` can be reached from `from` by following dependencies among the work orders in `within`. */
function reaches(from: string, target: string, listed: Map<string, GraphWorkOrder>, within: Set<string>): boolean {
  const seen = new Set<string>();
  const stack = [...(listed.get(from)?.dependsOn ?? [])];
  while (stack.length > 0) {
    const id = stack.pop()!;
    if (id === target) return true;
    if (seen.has(id) || !within.has(id)) continue;
    seen.add(id);
    stack.push(...(listed.get(id)?.dependsOn ?? []));
  }
  return false;
}
