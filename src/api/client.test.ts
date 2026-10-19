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
      getAdapterStatuses: () => base.getAdapterStatuses()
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
      getStatus: () => Promise.reject(new Error("Dream Studio database not found at X"))
    }) as DreamCommandClient;

    await expect(loadDreamCommandDashboard(client)).rejects.toThrow("Dream Studio database not found at X");
  });
});
