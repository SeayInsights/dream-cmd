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

describe("TauriDreamCommandClient conversion rules", () => {
  beforeEach(() => invoke.mockReset());

  it.each(routes)("%s camelCases an extra snake_case key even when the fixture has none", async (method, _command, _payload, _expected) => {
    invoke.mockResolvedValueOnce(method === "getAdapterStatuses" ? [{ extra_field: 1 }] : { extra_field: 1 });

    const result = (await (new TauriDreamCommandClient()[method] as () => Promise<unknown>)()) as Record<string, unknown> | Array<Record<string, unknown>>;
    const first = Array.isArray(result) ? result[0] : result;

    expect(first).toHaveProperty("extraField", 1);
    expect(first).not.toHaveProperty("extra_field");
  });

  it("never rewrites string values, only keys", async () => {
    invoke.mockResolvedValueOnce({ work_orders: [{ state: "in_progress", next_action: "run_it" }] });

    const result = await new TauriDreamCommandClient().getWorkOrders();

    expect(result.workOrders[0].state).toBe("in_progress");
    expect(result.workOrders[0].nextAction).toBe("run_it");
  });

  it("rejects with a real Error, not the raw string", async () => {
    invoke.mockRejectedValueOnce("boom from rust");

    const rejection = await new TauriDreamCommandClient().getStatus().then(
      () => null,
      (error: unknown) => error
    );

    expect(rejection).toBeInstanceOf(Error);
  });
});
