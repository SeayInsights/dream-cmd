import { describe, expect, it } from "vitest";
import { latestOpenWork } from "./nextAction";
import type { WorkOrder } from "./types";

const wo = (over: Partial<WorkOrder>): WorkOrder => ({
  id: "w",
  title: "t",
  projectId: "p1",
  state: "draft",
  status: "created",
  nextAction: "Do it",
  updatedAt: "2026-10-19 09:00:00",
  ...over
});

describe("latestOpenWork", () => {
  it("returns null when the project has no open work orders", () => {
    expect(latestOpenWork([wo({ state: "approved_placeholder" })], "p1")).toBeNull();
    expect(latestOpenWork([], "p1")).toBeNull();
  });

  it("ignores other projects and closed work", () => {
    const result = latestOpenWork(
      [wo({ id: "x", projectId: "p2", title: "other" }), wo({ id: "y", state: "approved_placeholder" })],
      "p1"
    );
    expect(result).toBeNull();
  });

  it("returns the most recently updated open work order with its state and time, not a canned instruction", () => {
    const result = latestOpenWork(
      [
        wo({ id: "old", title: "Old", updatedAt: "2026-10-01 00:00:00" }),
        wo({ id: "new", title: "New", state: "ready_for_review", status: "in_review", updatedAt: "2026-10-19T11:00:00+00:00" })
      ],
      "p1"
    );
    expect(result).toEqual({ title: "New", status: "in_review", updatedAt: "2026-10-19T11:00:00+00:00" });
  });

  it("orders mixed timestamp formats by instant, not by text", () => {
    const result = latestOpenWork(
      [
        wo({ id: "iso", title: "Iso nine", updatedAt: "2026-10-19T09:00:00+00:00" }),
        wo({ id: "space", title: "Space ten", updatedAt: "2026-10-19 10:00:00" })
      ],
      "p1"
    );
    expect(result?.title).toBe("Space ten");
  });
});
