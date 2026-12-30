// What the task list needs from Dream Studio, in plain types. The Rust command `get_work_order_graph` (through Tauri)
// implements it for the app; tests implement it with a stand-in. The components never see Tauri.

export interface GraphMilestone {
  id: string;
  title: string;
  status: string;
  /** Null when the milestone has no order; Dream Studio's queue puts those last. */
  orderIndex: number | null;
}

export interface GraphWorkOrder {
  id: string;
  title: string;
  /** As stored: created, in_progress, blocked, in_review, pushed or ci_issues. */
  status: string;
  workOrderType: string;
  milestoneId: string;
  sequenceOrder: number | null;
  blockReason: string | null;
  /** As stored, empty when there is none. Dream Studio's own queue breaks ties by it, compared as text. */
  createdAt: string;
  updatedAt: string;
  /** When Dream Studio recorded the close. Absent or null for work that is not closed, or from a runtime that does not send it. */
  closedAt?: string | null;
  /** As stored: blocker, defect, normal or backlog. Empty or absent when Dream Studio has none. */
  priority?: string;
  /** The ids this work order waits on, as stored: sorted, without repeats; a self-dependency is left in. */
  dependsOn: string[];
}

/** A work order that an open one depends on but that is not in the open list. */
export interface Referenced {
  id: string;
  title: string;
  status: string;
  projectId: string;
  sameProject: boolean;
  /** False when the dependency names an id with no work order behind it; the other fields are then empty. */
  exists: boolean;
}

export interface StatusCount {
  status: string;
  count: number;
}

export interface GraphTask {
  id: string;
  workOrderId: string;
  title: string;
  status: string;
}

export interface WorkOrderGraph {
  route: string;
  projectId: string;
  milestones: GraphMilestone[];
  /** The existing Tasks panel still receives only open work here. */
  workOrders: GraphWorkOrder[];
  /** Present on board-capable runtimes; excludes cancelled and deleted work. */
  closedWorkOrders?: GraphWorkOrder[];
  /** Present on board-capable runtimes; visible separately from Done. */
  cancelledWorkOrders?: GraphWorkOrder[];
  /** Project-scoped task rows in Dream Studio order. */
  tasks?: GraphTask[];
  referenced: Referenced[];
  /** Every one of the project's work orders by status, the ones not listed too. */
  countsByStatus: StatusCount[];
}

export interface WorkOrderGraphClient {
  /** Rejects with an Error carrying the reason, for example a project Dream Studio does not have. */
  graph(projectId: string): Promise<WorkOrderGraph>;
}
