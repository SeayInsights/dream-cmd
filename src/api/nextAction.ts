import type { WorkOrder } from "./types";

export interface NextAction {
  title: string;
  nextAction: string;
}

// The most recently updated open work order of a project, or null when it has none.
// "Open" is every state except approved_placeholder (closed work).
export function nextActionFor(workOrders: WorkOrder[], projectId: string): NextAction | null {
  const open = workOrders
    .filter((workOrder) => workOrder.projectId === projectId && workOrder.state !== "approved_placeholder")
    .sort((a, b) => b.updatedAt.localeCompare(a.updatedAt));
  return open.length > 0 ? { title: open[0].title, nextAction: open[0].nextAction } : null;
}
