import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import type { DreamCommandDashboardData } from "./api/types";
import { AppView } from "./App";

// A fixed dataset that exercises every panel. These snapshots exist so that changing anything the
// screen shows (a label, a heading, a state class, an empty message) is a visible, reviewed change.
function dataset(): DreamCommandDashboardData {
  const wo = (id: string, over: object = {}) => ({
    id,
    title: `Work ${id}`,
    projectId: "p1",
    state: "draft" as const,
    status: "created",
    nextAction: "Not started",
    updatedAt: `2026-10-19 10:${id.padStart(2, "0")}:00`,
    ...over
  });
  return {
    status: {
      route: "/api/dream-command/status",
      generatedAt: "2026-10-19T12:00:00Z",
      authority: { canonicalSource: "Dream Studio", projection: "Dream Command", mode: "read_only", mutationPolicy: ["No writes"] },
      operator: { environmentName: "local", activeFrame: "Observe", dataMode: "tauri" },
      adapters: []
    },
    projects: {
      route: "/api/dream-command/projects",
      projects: [
        { id: "p1", name: "Alpha", room: "First milestone", phase: "active", posture: "blocked", summary: "Alpha summary", signals: ["3 open work orders"], updatedAt: "2026-10-19 10:00:00" },
        { id: "p2", name: "Beta", room: "", phase: "paused", posture: "unknown", summary: "", signals: ["0 open work orders"], updatedAt: "2026-10-18 10:00:00" }
      ]
    },
    capabilities: {
      route: "/api/dream-command/capabilities",
      capabilities: [{ id: "skills-registry", name: "Skills registry", frame: "Observe", status: "placeholder", summary: "Not available yet" }]
    },
    freshness: {
      route: "/api/dream-command/intelligence-freshness",
      freshness: [
        { id: "last-handoff:p1", label: "Last session handoff", state: "fresh", age: "2026-10-19 11:00:00", source: "raw_handoffs", projectId: "p1" },
        { id: "gotcha-count", label: "12 gotchas in memory", state: "unknown", age: "", source: "reg_gotchas", projectId: "*" }
      ]
    },
    workOrders: {
      route: "/api/dream-command/work-orders",
      workOrders: [
        wo("1", { status: "in_progress", nextAction: "in_progress, last updated 2026-10-19 10:01:00" }),
        wo("2", { state: "blocked", status: "blocked", nextAction: "Blocked: waiting on review" }),
        wo("3", { state: "ready_for_review", status: "in_review", nextAction: "in_review, last updated 2026-10-19 10:03:00" }),
        wo("4", { state: "approved_placeholder", status: "closed", nextAction: "Closed" }),
        wo("5", { projectId: "p2" })
      ]
    },
    approvals: {
      route: "/api/dream-command/approvals",
      approvals: [{ id: "a1", workOrderId: "1", title: "Approval title", state: "pending", risk: "unknown", note: "" }]
    },
    evidence: {
      route: "/api/dream-command/evidence",
      evidence: [{ id: "e1", title: "Handoff topic", projectId: "p1", kind: "handoff", status: "available", summary: "Handoff summary", capturedAt: "2026-10-19 11:00:00" }]
    },
    contractAtlas: {
      route: "/api/dream-command/contract-atlas",
      nodes: [
        { id: "dream-studio", label: "Dream Studio", kind: "authority", state: "canonical" },
        { id: "dream-command", label: "Dream Command", kind: "operator_surface", state: "projected" },
        { id: "a1", label: "Adapter One", kind: "adapter", state: "placeholder" }
      ],
      edges: [
        { from: "dream-studio", to: "dream-command", label: "projects to" },
        { from: "dream-studio", to: "a1", label: "projection" },
        { from: "dream-studio", to: "a2", label: "executor" },
        { from: "dream-studio", to: "a3", label: "reviewer" },
        { from: "dream-studio", to: "a4", label: "observer" },
        { from: "dream-studio", to: "a5", label: "fifth edge" }
      ]
    },
    adapters: [
      { id: "claude", name: "Claude Code", state: "unknown", scope: "claude", note: "projection" },
      { id: "codex", name: "Codex", state: "offline", scope: "codex", note: "role-disabled" }
    ],
    errors: []
  };
}

const render = (data: DreamCommandDashboardData, selectedId: string) =>
  renderToStaticMarkup(<AppView data={data} selectedId={selectedId} onSelect={() => {}} />);

describe("AppView rendered output", () => {
  it("renders the selected project's full screen", () => {
    expect(render(dataset(), "p1")).toMatchSnapshot();
  });

  it("renders another project's screen", () => {
    expect(render(dataset(), "p2")).toMatchSnapshot();
  });

  it("renders every empty state", () => {
    const data = dataset();
    data.workOrders.workOrders = [];
    data.evidence.evidence = [];
    data.approvals.approvals = [];
    data.freshness.freshness = [];
    data.capabilities.capabilities = [];
    data.adapters = [];
    data.contractAtlas = { route: data.contractAtlas.route, nodes: [], edges: [] };
    expect(render(data, "p1")).toMatchSnapshot();
  });

  it("renders the failed-route screen with its banner and explicit failures", () => {
    const data = dataset();
    data.errors = [
      { route: "approvals", message: "no such table: x" },
      { route: "evidence", message: "boom" }
    ];
    data.approvals.approvals = [];
    expect(render(data, "p1")).toMatchSnapshot();
  });

  it("renders the no-projects screen", () => {
    const data = dataset();
    data.projects.projects = [];
    data.errors = [{ route: "projects", message: "no such table: business_projects" }];
    expect(render(data, "")).toMatchSnapshot();
  });
});
