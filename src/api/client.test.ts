import { describe, expect, it } from "vitest";
import { loadDreamCommandDashboard } from "./client";
import { FixtureDreamCommandClient } from "./FixtureDreamCommandClient";
import type { DreamCommandClient } from "./types";

describe("loadDreamCommandDashboard", () => {
  it("keeps the dashboard when one route fails and reports that route's error", async () => {
    const base = new FixtureDreamCommandClient();
    const client: DreamCommandClient = {
      getStatus: () => base.getStatus(),
      getProjects: () => base.getProjects(),
      getCapabilities: () => Promise.reject(new Error("no such table: reg_skills")),
      getIntelligenceFreshness: () => base.getIntelligenceFreshness(),
      getWorkOrders: () => base.getWorkOrders(),
      getApprovals: () => base.getApprovals(),
      getEvidence: () => base.getEvidence(),
      getContractAtlas: () => base.getContractAtlas(),
      getAdapterStatuses: () => base.getAdapterStatuses(),
      getTimeline: (query) => base.getTimeline(query)
    };

    const data = await loadDreamCommandDashboard(client);

    expect(data.status.route).toBe("/api/dream-command/status");
    expect(data.projects.projects.length).toBeGreaterThan(0);
    expect(data.capabilities.capabilities).toEqual([]);
    expect(data.errors).toEqual([{ route: "capabilities", message: "no such table: reg_skills" }]);
  });

  it("reports no errors when every route succeeds", async () => {
    const data = await loadDreamCommandDashboard(new FixtureDreamCommandClient());

    expect(data.errors).toEqual([]);
  });

  it("still rejects when the status route itself fails, because nothing can render without it", async () => {
    const base = new FixtureDreamCommandClient();
    const client = Object.assign(Object.create(base), {
      getStatus: () => Promise.reject(new Error("Failed to open Dream Studio database: disk I/O error"))
    }) as DreamCommandClient;

    await expect(loadDreamCommandDashboard(client)).rejects.toThrow("disk I/O error");
  });

  it("treats a missing Dream Studio database as a state, not a failure: everything is empty and says why", async () => {
    const base = new FixtureDreamCommandClient();
    const client = Object.assign(Object.create(base), {
      getStatus: () => Promise.reject(new Error("Dream Studio database not found at X"))
    }) as DreamCommandClient;

    const data = await loadDreamCommandDashboard(client);

    expect(data.dreamStudio).toEqual({ connected: false, detail: "Dream Studio database not found at X" });
    expect(data.projects.projects).toEqual([]);
    expect(data.errors).toEqual([]);
  });
});

describe("loadDreamCommandDashboard fallbacks", () => {
  const cases: Array<[string, keyof DreamCommandClient, string, (d: Awaited<ReturnType<typeof loadDreamCommandDashboard>>) => unknown, unknown]> = [
    ["projects", "getProjects", "/api/dream-command/projects", (d) => d.projects, { route: "/api/dream-command/projects", projects: [] }],
    ["capabilities", "getCapabilities", "/api/dream-command/capabilities", (d) => d.capabilities, { route: "/api/dream-command/capabilities", capabilities: [] }],
    ["freshness", "getIntelligenceFreshness", "/api/dream-command/intelligence-freshness", (d) => d.freshness, { route: "/api/dream-command/intelligence-freshness", freshness: [] }],
    ["work-orders", "getWorkOrders", "/api/dream-command/work-orders", (d) => d.workOrders, { route: "/api/dream-command/work-orders", workOrders: [] }],
    ["approvals", "getApprovals", "/api/dream-command/approvals", (d) => d.approvals, { route: "/api/dream-command/approvals", approvals: [] }],
    ["evidence", "getEvidence", "/api/dream-command/evidence", (d) => d.evidence, { route: "/api/dream-command/evidence", evidence: [] }],
    ["contract-atlas", "getContractAtlas", "/api/dream-command/contract-atlas", (d) => d.contractAtlas, { route: "/api/dream-command/contract-atlas", nodes: [], edges: [] }],
    ["adapters", "getAdapterStatuses", "", (d) => d.adapters, []]
  ];

  it.each(cases)("a failing %s route reports its name and degrades to an empty value", async (name, method, _route, pick, fallback) => {
    const base = new FixtureDreamCommandClient();
    const client = Object.assign(Object.create(base), {
      [method]: () => Promise.reject(new Error("boom"))
    }) as DreamCommandClient;

    const data = await loadDreamCommandDashboard(client);

    expect(data.errors).toEqual([{ route: name, message: "boom" }]);
    expect(pick(data)).toEqual(fallback);
  });
});
