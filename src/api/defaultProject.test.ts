import { describe, expect, it } from "vitest";
import { pickDefaultProjectId } from "./defaultProject";
import type { DreamProject } from "./types";

const project = (id: string): DreamProject => ({
  id,
  name: id,
  room: "",
  phase: "active",
  posture: "nominal",
  summary: "",
  signals: [],
  updatedAt: ""
});

describe("pickDefaultProjectId", () => {
  it("returns null when there are no projects, so the app can show an empty state instead of crashing", () => {
    expect(pickDefaultProjectId([])).toBeNull();
  });

  it("prefers the dream-command project when present", () => {
    expect(pickDefaultProjectId([project("other"), project("dream-command")])).toBe("dream-command");
  });

  it("prefers the active project over a merely most-recent one when there is no dream-command id", () => {
    const paused = { ...project("a"), phase: "paused" };
    const active = { ...project("b"), phase: "active" };
    expect(pickDefaultProjectId([paused, active])).toBe("b");
  });

  it("falls back to the first project", () => {
    expect(pickDefaultProjectId([project("a"), project("b")])).toBe("a");
  });
});
