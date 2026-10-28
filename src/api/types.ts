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
}
