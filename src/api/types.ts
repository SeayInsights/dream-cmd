export type DataMode = "fixture" | "api" | "tauri";

export type FreshnessState = "fresh" | "watch" | "stale" | "unknown";

export type AttentionLevel = "nominal" | "watch" | "action" | "blocked" | "unknown";

export type AdapterState = "online" | "paused" | "degraded" | "offline" | "unknown";

export type WorkOrderState = "draft" | "ready_for_review" | "blocked" | "approved_placeholder";

export type ApprovalState = "pending" | "held" | "placeholder_only";

export interface DreamCommandStatusResponse {
  route: "/api/dream-command/status";
  generatedAt: string;
  authority: {
    canonicalSource: "Dream Studio";
    projection: "Dream Command";
    mode: "read_only";
    mutationPolicy: string[];
  };
  operator: {
    environmentName: string;
    activeFrame: "Observe" | "Assist" | "Operate";
    dataMode: DataMode;
  };
  adapters: AdapterStatus[];
}

export interface DreamProject {
  id: string;
  name: string;
  /** Registered Dream Studio project_path; absent on older read sources. */
  path?: string | null;
  room: string;
  phase: string;
  posture: AttentionLevel;
  summary: string;
  signals: string[];
  updatedAt: string;
}

export interface DreamCommandProjectsResponse {
  route: "/api/dream-command/projects";
  projects: DreamProject[];
}

export interface Capability {
  id: string;
  name: string;
  frame: "Observe" | "Assist" | "Operate";
  status: "available" | "placeholder" | "disabled";
  summary: string;
}

export interface DreamCommandCapabilitiesResponse {
  route: "/api/dream-command/capabilities";
  capabilities: Capability[];
}

export interface FreshnessSignal {
  id: string;
  label: string;
  state: FreshnessState;
  age: string;
  source: string;
  /** The project this signal is about, or "*" for a signal about everything. Any other value belongs to no room. */
  projectId: string;
}

export interface DreamCommandFreshnessResponse {
  route: "/api/dream-command/intelligence-freshness";
  freshness: FreshnessSignal[];
}

export interface WorkOrder {
  id: string;
  title: string;
  projectId: string;
  state: WorkOrderState;
  status: string;
  nextAction: string;
  updatedAt: string;
}

export interface DreamCommandWorkOrdersResponse {
  route: "/api/dream-command/work-orders";
  workOrders: WorkOrder[];
}

export interface Approval {
  id: string;
  workOrderId: string;
  title: string;
  state: ApprovalState;
  risk: "low" | "medium" | "high" | "unknown";
  note: string;
}

export interface DreamCommandApprovalsResponse {
  route: "/api/dream-command/approvals";
  approvals: Approval[];
}

export interface EvidenceItem {
  id: string;
  title: string;
  projectId: string;
  kind: "report" | "log" | "snapshot" | "handoff";
  status: "available" | "placeholder";
  summary: string;
  capturedAt: string;
}

export interface DreamCommandEvidenceResponse {
  route: "/api/dream-command/evidence";
  evidence: EvidenceItem[];
}

export interface ContractAtlasNode {
  id: string;
  label: string;
  kind: "authority" | "adapter" | "facade_route" | "operator_surface";
  state: "canonical" | "projected" | "placeholder";
}

export interface ContractAtlasEdge {
  from: string;
  to: string;
  label: string;
}

export interface DreamCommandContractAtlasResponse {
  route: "/api/dream-command/contract-atlas";
  nodes: ContractAtlasNode[];
  edges: ContractAtlasEdge[];
}

export interface AdapterStatus {
  id: string;
  name: string;
  state: AdapterState;
  scope: string;
  note: string;
}

export interface DashboardRouteError {
  route: string;
  message: string;
}

export interface DreamCommandDashboardData {
  status: DreamCommandStatusResponse;
  projects: DreamCommandProjectsResponse;
  capabilities: DreamCommandCapabilitiesResponse;
  freshness: DreamCommandFreshnessResponse;
  workOrders: DreamCommandWorkOrdersResponse;
  approvals: DreamCommandApprovalsResponse;
  evidence: DreamCommandEvidenceResponse;
  contractAtlas: DreamCommandContractAtlasResponse;
  adapters: AdapterStatus[];
  errors: DashboardRouteError[];
  /** Set when no Dream Studio database was found. Everything else here is then empty: the app still works for folders and chats. */
  dreamStudio?: { connected: false; detail: string };
}

/** Version 1 is a read model. A record points back to its source; it does not own project state. */
export interface TimelineQuery {
  /** Omit to investigate all projects, including events with no project link. */
  projectId?: string;
  /** Inclusive RFC 3339 instant. */
  from?: string;
  /** Exclusive RFC 3339 instant. */
  to?: string;
  /** Descending keyset cursor returned by the previous page. */
  cursor?: { at: string; id: string };
  /** Page size, 1 through 500; defaults to 200. */
  limit?: number;
}

export interface TimelineRecord {
  /** Canonical event id, or milestone_due:<milestone id> for a dated milestone. */
  id: string;
  temporalKind: "actual" | "planned";
  source: "dream_studio.business_canonical_events" | "dream_studio.business_milestones";
  sourceId: string;
  /** Canonical event type, or milestone_due for a dated milestone. */
  recordType: string;
  at: string;
  /** A date-only due marker covers a calendar day; it is not a midnight deadline. */
  timePrecision: "instant" | "day";
  /** Canonical ingestion time for actual events; null for a current due-date marker. */
  ingestedAt: string | null;
  projectId: string | null;
  milestoneId: string | null;
  workOrderId: string | null;
  taskId: string | null;
  correlationId: string | null;
  subjectTitle: string | null;
}

export interface TimelineSource {
  id: string;
  status: "available" | "not_connected";
  note: string;
}

export interface DreamCommandTimelineResponse {
  route: "/api/dream-command/timeline/v1";
  version: 1;
  records: TimelineRecord[];
  /** Null when the page is complete. */
  nextCursor: { at: string; id: string } | null;
  sources: TimelineSource[];
}

export interface DreamCommandClient {
  getStatus(): Promise<DreamCommandStatusResponse>;
  getProjects(): Promise<DreamCommandProjectsResponse>;
  getCapabilities(): Promise<DreamCommandCapabilitiesResponse>;
  getIntelligenceFreshness(): Promise<DreamCommandFreshnessResponse>;
  getWorkOrders(): Promise<DreamCommandWorkOrdersResponse>;
  getApprovals(): Promise<DreamCommandApprovalsResponse>;
  getEvidence(): Promise<DreamCommandEvidenceResponse>;
  getContractAtlas(): Promise<DreamCommandContractAtlasResponse>;
  getAdapterStatuses(): Promise<AdapterStatus[]>;
  getTimeline(query: TimelineQuery): Promise<DreamCommandTimelineResponse>;
}
