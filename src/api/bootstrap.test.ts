import { describe, expect, it } from "vitest";
import { bootstrap } from "./bootstrap";
import { FixtureDreamCommandClient } from "./FixtureDreamCommandClient";
import type { DreamCommandClient } from "./types";

describe("bootstrap", () => {
  it("returns the dashboard and picks the default project", async () => {
    const result = await bootstrap(new FixtureDreamCommandClient());
    expect("error" in result).toBe(false);
    if ("error" in result) return;
    expect(result.data.projects.projects.length).toBeGreaterThan(0);
    expect(result.selectedId).not.toBe("");
  });

  it("returns an empty selection when there are no projects", async () => {
    const base = new FixtureDreamCommandClient();
    const client = Object.assign(Object.create(base), {
      getProjects: async () => ({ route: "/api/dream-command/projects", projects: [] })
    }) as DreamCommandClient;
    const result = await bootstrap(client);
    if ("error" in result) throw new Error("should not fail");
    expect(result.selectedId).toBe("");
  });

  it("turns a failing status route into an error message, never a thrown rejection", async () => {
    const base = new FixtureDreamCommandClient();
    const client = Object.assign(Object.create(base), {
      getStatus: () => Promise.reject(new Error("Failed to open Dream Studio database: disk I/O error"))
    }) as DreamCommandClient;
    expect(await bootstrap(client)).toEqual({ error: "Failed to open Dream Studio database: disk I/O error" });
  });

  it("describes a string rejection by its own text", async () => {
    const base = new FixtureDreamCommandClient();
    const client = Object.assign(Object.create(base), {
      getStatus: () => Promise.reject("plain string")
    }) as DreamCommandClient;
    expect(await bootstrap(client)).toEqual({ error: "plain string" });
  });
});
