import { beforeEach, describe, expect, it, vi } from "vitest";

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

import { TauriDreamCommandClient } from "./TauriDreamCommandClient";

// Every DreamCommandClient method must call its own Rust command and camelCase the payload.
const routes: Array<[keyof TauriDreamCommandClient, string, unknown, unknown]> = [
  ["getStatus", "get_status", { generated_at: "x" }, { generatedAt: "x" }],
  ["getProjects", "get_projects", { projects: [{ updated_at: "x" }] }, { projects: [{ updatedAt: "x" }] }],
  ["getCapabilities", "get_capabilities", { capabilities: [{ id: "c" }] }, { capabilities: [{ id: "c" }] }],
  ["getIntelligenceFreshness", "get_freshness", { freshness: [{ id: "f" }] }, { freshness: [{ id: "f" }] }],
  ["getWorkOrders", "get_work_orders", { work_orders: [{ project_id: "p", next_action: "n" }] }, { workOrders: [{ projectId: "p", nextAction: "n" }] }],
  ["getApprovals", "get_approvals", { approvals: [{ work_order_id: "w" }] }, { approvals: [{ workOrderId: "w" }] }],
  ["getEvidence", "get_evidence", { evidence: [{ captured_at: "x", project_id: "p" }] }, { evidence: [{ capturedAt: "x", projectId: "p" }] }],
  ["getContractAtlas", "get_contract_atlas", { nodes: [], edges: [] }, { nodes: [], edges: [] }],
  ["getAdapterStatuses", "get_adapters", [{ id: "a" }], [{ id: "a" }]]
];

describe("TauriDreamCommandClient routes", () => {
  beforeEach(() => invoke.mockReset());

  it.each(routes)("%s calls %s and camelCases the payload", async (method, command, payload, expected) => {
    invoke.mockResolvedValueOnce(payload);

    const result = await (new TauriDreamCommandClient()[method] as () => Promise<unknown>)();

    expect(invoke).toHaveBeenCalledWith(command);
    expect(result).toEqual(expected);
  });

  it.each(routes)("%s rejects with an Error carrying the Rust message", async (method, _command, _payload, _expected) => {
    invoke.mockRejectedValueOnce("boom from rust");

    await expect((new TauriDreamCommandClient()[method] as () => Promise<unknown>)()).rejects.toThrow("boom from rust");
  });
});
