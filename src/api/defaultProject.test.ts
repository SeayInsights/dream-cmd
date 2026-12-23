import { describe, expect, it } from "vitest";
import { pickDefaultProjectId, projectForFolder } from "./defaultProject";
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

describe("projectForFolder", () => {
  it("matches a registered Windows folder across slash style, case and trailing separator", () => {
    const projects = [{ ...project("studio"), path: "C:\\Users\\danni\\builds\\dream-studio" }];
    expect(projectForFolder(projects, "c:/users/danni/builds/DREAM-STUDIO/" )?.id).toBe("studio");
  });

  it("does not bind an unrelated or unregistered folder to a project", () => {
    const projects = [{ ...project("studio"), path: "C:/builds/dream-studio" }];
    expect(projectForFolder(projects, "C:/builds/dream-command")).toBeNull();
    expect(projectForFolder(projects, "")).toBeNull();
  });
});

describe("pickDefaultProjectId", () => {
  it("returns null when there are no projects, so the app can show an empty state instead of crashing", () => {
    expect(pickDefaultProjectId([])).toBeNull();
  });

  it("does not special-case a fixture id: an active project beats a non-active one named dream-command", () => {
    const fixtureLike = { ...project("dream-command"), phase: "paused" };
    const active = { ...project("a4befdce"), phase: "active" };
    expect(pickDefaultProjectId([fixtureLike, active])).toBe("a4befdce");
  });

  it("prefers the active project over a merely most-recent one when there is no dream-command id", () => {
    const paused = { ...project("a"), phase: "paused" };
    const active = { ...project("b"), phase: "active" };
    expect(pickDefaultProjectId([paused, active])).toBe("b");
  });

  it("falls back to the first project when none is active", () => {
    const paused = (id: string) => ({ ...project(id), phase: "paused" });
    expect(pickDefaultProjectId([paused("a"), paused("b")])).toBe("a");
  });
});
