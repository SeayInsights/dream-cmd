import type { WorkOrder, WorkOrderState } from "./types";

export interface LatestOpenWork {
  title: string;
  state: WorkOrderState;
  updatedAt: string;
}

// The most recently updated open work order of a project, or null when it has none. This is what
// was touched last, not a recommendation: Dream Studio's own `ds work-order next` decides what to
// do next from dependencies and ordering. "Open" is every state except approved_placeholder.
export function latestOpenWork(workOrders: WorkOrder[], projectId: string): LatestOpenWork | null {
  const open = workOrders
    .filter((workOrder) => workOrder.projectId === projectId && workOrder.state !== "approved_placeholder")
    .sort((a, b) => b.updatedAt.localeCompare(a.updatedAt));
  return open.length > 0 ? { title: open[0].title, state: open[0].state, updatedAt: open[0].updatedAt } : null;
}
