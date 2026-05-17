import { describe, expect, it } from "vitest";
import { FixtureDreamCommandClient } from "./FixtureDreamCommandClient";
import { loadDreamCommandDashboard } from "./client";

describe("FixtureDreamCommandClient", () => {
  it("loads every Dream Command facade fixture", async () => {
    const data = await loadDreamCommandDashboard(new FixtureDreamCommandClient());

    expect(data.status.route).toBe("/api/dream-command/status");
    expect(data.projects.route).toBe("/api/dream-command/projects");
    expect(data.capabilities.route).toBe("/api/dream-command/capabilities");
    expect(data.freshness.route).toBe("/api/dream-command/intelligence-freshness");
    expect(data.workOrders.route).toBe("/api/dream-command/work-orders");
    expect(data.approvals.route).toBe("/api/dream-command/approvals");
    expect(data.evidence.route).toBe("/api/dream-command/evidence");
    expect(data.contractAtlas.route).toBe("/api/dream-command/contract-atlas");
    expect(data.adapters.length).toBeGreaterThan(0);
  });

  it("keeps fixture payloads isolated between reads", async () => {
    const client = new FixtureDreamCommandClient();
    const first = await client.getProjects();
    first.projects[0].name = "mutated in test";

    const second = await client.getProjects();
    expect(second.projects[0].name).toBe("Dream Studio");
  });
});
