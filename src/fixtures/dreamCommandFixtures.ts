import type {
  AdapterStatus,
  DreamCommandApprovalsResponse,
  DreamCommandCapabilitiesResponse,
  DreamCommandContractAtlasResponse,
  DreamCommandEvidenceResponse,
  DreamCommandFreshnessResponse,
  DreamCommandProjectsResponse,
  DreamCommandStatusResponse,
  DreamCommandWorkOrdersResponse
} from "../api/types";

const generatedAt = "2026-05-15T09:30:00-04:00";

export const projectsFixture: DreamCommandProjectsResponse = {
  route: "/api/dream-command/projects",
  projects: [
    {
      id: "dream-studio",
      name: "Dream Studio",
      path: "C:/dream-studio",
      room: "Canonical Authority",
      phase: "worked separately",
      posture: "watch",
      summary: "Source of truth remains external to Dream Command.",
      signals: ["Facade payloads only", "Runtime state out of scope", "Mutation locked"],
      updatedAt: "2026-05-15T09:28:00-04:00"
    },
    {
      id: "dream-command",
      name: "Dream Command",
      path: "C:/dream-command",
      room: "Operator Environment",
      phase: "read-only shell foundation",
      posture: "nominal",
      summary: "Fixture-driven command surface for Observe, Assist, and Operate framing.",
      signals: ["Fixture mode active", "Facade contracts drafted", "Execution disabled"],
      updatedAt: "2026-05-15T09:29:00-04:00"
    },
    {
      id: "dream-room-prototype",
      name: "Dream Room Prototype",
      path: "C:/dream-room-prototype",
      room: "Workspace Mode",
      phase: "placeholder",
      posture: "action",
      summary: "Project/workspace mode concept awaiting real facade route wiring.",
      signals: ["Selector present", "No project registry copied", "Import disabled"],
      updatedAt: "2026-05-15T09:25:00-04:00"
    }
  ]
};

export const capabilitiesFixture: DreamCommandCapabilitiesResponse = {
  route: "/api/dream-command/capabilities",
  capabilities: [
    {
      id: "observe-state",
      name: "Observe State",
      frame: "Observe",
      status: "available",
      summary: "Read facade status, rooms, freshness, adapter posture, and evidence summaries."
    },
    {
      id: "assist-handoff",
      name: "Prepare Handoff",
      frame: "Assist",
      status: "placeholder",
      summary: "Placeholder for future AI work preparation and import review."
    },
    {
      id: "operate-approval",
      name: "Route Approval",
      frame: "Operate",
      status: "placeholder",
      summary: "Placeholder for future validation, approval, and route control."
    }
  ]
};

export const freshnessFixture: DreamCommandFreshnessResponse = {
  route: "/api/dream-command/intelligence-freshness",
  freshness: [
    {
      id: "contract-atlas",
      label: "Contract Atlas",
      state: "fresh",
      age: "fixture snapshot",
      source: "/api/dream-command/contract-atlas",
      projectId: "*"
    },
    {
      id: "work-orders",
      label: "Work Orders",
      state: "watch",
      age: "fixture snapshot",
      source: "/api/dream-command/work-orders",
      projectId: "*"
    },
    {
      id: "evidence",
      label: "Evidence",
      state: "unknown",
      age: "placeholder",
      source: "/api/dream-command/evidence",
      projectId: "*"
    }
  ]
};

export const workOrdersFixture: DreamCommandWorkOrdersResponse = {
  route: "/api/dream-command/work-orders",
  workOrders: [
    {
      id: "wo-readonly-shell",
      title: "Dream Command read-only shell foundation",
      projectId: "dream-command",
      state: "ready_for_review",
      status: "in_review",
      nextAction: "Review fixture contracts and shell layout.",
      updatedAt: "2026-05-15T09:30:00-04:00"
    },
    {
      id: "wo-assist-import",
      title: "Assist import lane",
      projectId: "dream-room-prototype",
      state: "draft",
      status: "created",
      nextAction: "Keep disabled until facade import contract is approved.",
      updatedAt: "2026-05-15T09:20:00-04:00"
    }
  ]
};

export const approvalsFixture: DreamCommandApprovalsResponse = {
  route: "/api/dream-command/approvals",
  approvals: [
    {
      id: "approval-placeholder-1",
      workOrderId: "wo-readonly-shell",
      title: "Read-only foundation review",
      state: "placeholder_only",
      risk: "low",
      note: "Display only. No approval submission is implemented."
    },
    {
      id: "approval-placeholder-2",
      workOrderId: "wo-assist-import",
      title: "Assist import gate",
      state: "held",
      risk: "medium",
      note: "Held until import normalization is defined by Dream Studio authority."
    }
  ]
};

export const evidenceFixture: DreamCommandEvidenceResponse = {
  route: "/api/dream-command/evidence",
  evidence: [
    {
      id: "ev-shell-closeout",
      title: "Shell foundation closeout",
      projectId: "dream-command",
      kind: "report",
      status: "available",
      summary: "Local build and validation record for the fixture shell.",
      capturedAt: generatedAt
    },
    {
      id: "ev-api-capture",
      title: "Captured Dream Studio facade payload",
      projectId: "dream-studio",
      kind: "snapshot",
      status: "placeholder",
      summary: "Reserved for future captured payloads. Not reading Dream Studio directly.",
      capturedAt: generatedAt
    }
  ]
};

export const contractAtlasFixture: DreamCommandContractAtlasResponse = {
  route: "/api/dream-command/contract-atlas",
  nodes: [
    { id: "dream-studio", label: "Dream Studio", kind: "authority", state: "canonical" },
    { id: "dream-command", label: "Dream Command", kind: "operator_surface", state: "projected" },
    { id: "status-route", label: "Status facade", kind: "facade_route", state: "projected" },
    { id: "projects-route", label: "Projects facade", kind: "facade_route", state: "projected" },
    { id: "assist-lane", label: "Assist lane", kind: "adapter", state: "placeholder" },
    { id: "operate-lane", label: "Operate lane", kind: "adapter", state: "placeholder" }
  ],
  edges: [
    { from: "dream-studio", to: "status-route", label: "normalizes" },
    { from: "dream-studio", to: "projects-route", label: "normalizes" },
    { from: "status-route", to: "dream-command", label: "projects into" },
    { from: "projects-route", to: "dream-command", label: "projects into" },
    { from: "assist-lane", to: "dream-command", label: "visible as disabled lane" },
    { from: "operate-lane", to: "dream-command", label: "visible as disabled lane" }
  ]
};

export const adaptersFixture: AdapterStatus[] = [
  {
    id: "codex",
    name: "Codex",
    state: "paused",
    scope: "implementation adapter",
    note: "No provider API calls from the shell."
  },
  {
    id: "claude",
    name: "Claude",
    state: "paused",
    scope: "external adapter",
    note: "Displayed as adapter posture only."
  },
  {
    id: "mcp",
    name: "MCP",
    state: "degraded",
    scope: "future routing substrate",
    note: "No restart or lifecycle controls."
  },
  {
    id: "shell",
    name: "Shell Tools",
    state: "offline",
    scope: "raw terminal execution",
    note: "Execution intentionally absent."
  }
];

export const statusFixture: DreamCommandStatusResponse = {
  route: "/api/dream-command/status",
  generatedAt,
  authority: {
    canonicalSource: "Dream Studio",
    projection: "Dream Command",
    mode: "read_only",
    mutationPolicy: [
      "No Dream Studio mutation",
      "No local SQLite writes",
      "No provider API calls",
      "No approval submission"
    ]
  },
  operator: {
    environmentName: "Dream Command fixture shell",
    activeFrame: "Observe",
    dataMode: "fixture"
  },
  adapters: adaptersFixture
};
