import { describe, expect, it } from "vitest";
import { nextActionFor } from "./nextAction";
import type { WorkOrder } from "./types";

const wo = (over: Partial<WorkOrder>): WorkOrder => ({
  id: "w",
  title: "t",
  projectId: "p1",
  state: "draft",
  nextAction: "Do it",
  updatedAt: "2026-10-19 09:00:00",
  ...over
});

describe("nextActionFor", () => {
  it("returns null when the project has no open work orders", () => {
    expect(nextActionFor([wo({ state: "approved_placeholder" })], "p1")).toBeNull();
    expect(nextActionFor([], "p1")).toBeNull();
  });

  it("ignores other projects and closed work", () => {
    const result = nextActionFor(
      [wo({ id: "x", projectId: "p2", title: "other" }), wo({ id: "y", state: "approved_placeholder" })],
      "p1"
    );
    expect(result).toBeNull();
  });

  it("returns the most recently updated open work order for the project", () => {
    const result = nextActionFor(
      [wo({ id: "old", title: "Old", updatedAt: "2026-10-01 00:00:00" }), wo({ id: "new", title: "New", nextAction: "Run it" })],
      "p1"
    );
    expect(result).toEqual({ title: "New", nextAction: "Run it" });
  });
});
