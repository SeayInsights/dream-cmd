import { beforeEach, describe, expect, it, vi } from "vitest";

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

import { tauriWorkOrderGraphClient } from "./tauriWorkOrders";

describe("tauriWorkOrderGraphClient", () => {
  beforeEach(() => invoke.mockReset());

  it("asks get_work_order_graph for the project, by its camel-case argument name, and passes the answer on unchanged", async () => {
    const answer = { route: "/x", projectId: "p1", milestones: [], workOrders: [], referenced: [], countsByStatus: [] };
    invoke.mockResolvedValueOnce(answer);
    await expect(tauriWorkOrderGraphClient.graph("p1")).resolves.toBe(answer);
    expect(invoke).toHaveBeenCalledTimes(1);
    expect(invoke).toHaveBeenCalledWith("get_work_order_graph", { projectId: "p1" });
  });

  it("sends nothing but the project id", async () => {
    invoke.mockResolvedValueOnce({});
    await tauriWorkOrderGraphClient.graph("abc");
    expect(Object.keys(invoke.mock.calls[0][1])).toEqual(["projectId"]);
  });

  it("turns the string Rust sends for an error into an Error that carries it", async () => {
    invoke.mockRejectedValueOnce("project nope not found in Dream Studio");
    const failure = tauriWorkOrderGraphClient.graph("nope");
    await expect(failure).rejects.toBeInstanceOf(Error);
    await expect(failure).rejects.toThrow("project nope not found in Dream Studio");
  });

  it("leaves an Error as it is", async () => {
    const error = new Error("boom");
    invoke.mockRejectedValueOnce(error);
    await expect(tauriWorkOrderGraphClient.graph("p")).rejects.toBe(error);
  });
});
