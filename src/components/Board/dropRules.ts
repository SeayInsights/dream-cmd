import type { GraphWorkOrder } from "../TasksPanel/workOrderGraph";

export type Column = "ready" | "progress" | "review" | "waiting" | "done";

/** What dropping a card on a column does. `refused` always says why, so a drop never fails silently. */
export type DropOutcome =
  | { kind: "same" }
  | { kind: "review" | "done" | "unblock" | "block" }
  | { kind: "refused"; why: string };

export interface DropContext {
  /** Dream Studio accepts governed Board edits (review, block, unblock). */
  governed: boolean;
  /** In progress, but a task is not finished yet. */
  held: boolean;
  column: Column;
}

/**
 * The only moves the Board can make are the ones Dream Studio lets it make: send in-progress work to review, close it with a reason,
 * block it, unblock it. Everything else is refused with the reason, because the Board never writes a status itself.
 */
export function dropOutcome(work: GraphWorkOrder, target: Column, context: DropContext): DropOutcome {
  if (target === context.column) return { kind: "same" };
  if (work.status === "closed" || work.status === "cancelled" || work.status === "deleted") return { kind: "refused", why: `${work.status === "closed" ? "Closed" : "Cancelled"} work stays where it is on the Board.` };
  if (target === "done") return context.held ? { kind: "refused", why: "This stays in progress until every task on it is finished, so it cannot be closed from here yet." } : { kind: "done" };
  if (target === "progress") return { kind: "refused", why: "Work moves to In Progress when an agent session starts it in Dream Studio, not by dragging." };
  if (target === "ready") {
    if (work.status === "blocked") return context.governed ? { kind: "unblock" } : { kind: "refused", why: "Install a Dream Studio version with governed Board edits to unblock work here." };
    return { kind: "refused", why: "A work order is Ready when nothing it depends on is still open. Finish or remove the dependency in the panel on the right." };
  }
  if (target === "review") {
    if (work.status !== "in_progress") return { kind: "refused", why: "Only work in progress can go to review. Start it first." };
    if (context.held) return { kind: "refused", why: "This stays in progress until every task on it is finished, so it cannot go to review yet." };
    return context.governed ? { kind: "review" } : { kind: "refused", why: "Install a Dream Studio version with governed Board edits to send work to review here." };
  }
  // target === "waiting"
  return context.governed ? { kind: "block" } : { kind: "refused", why: "Install a Dream Studio version with governed Board edits to block work here." };
}
