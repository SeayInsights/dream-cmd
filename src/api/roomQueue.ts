import { newestFirst } from "./time";
import type { WorkOrder } from "./types";

export interface RoomQueue {
  items: WorkOrder[];
  hidden: number;
  total: number;
}

// A project's open work, newest first, capped so one busy project cannot render hundreds of rows.
// Closed work (approved_placeholder) is not queue material.
export function roomQueue(workOrders: WorkOrder[], projectId: string, limit = 25): RoomQueue {
  const open = workOrders
    .filter((workOrder) => workOrder.projectId === projectId && workOrder.state !== "approved_placeholder")
    .sort((a, b) => newestFirst(a.updatedAt, b.updatedAt));
  return { items: open.slice(0, limit), hidden: Math.max(0, open.length - limit), total: open.length };
}
