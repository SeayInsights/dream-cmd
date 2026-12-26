import { describe, expect, it } from "vitest";
import readme from "../README.md?raw";

describe("README", () => {
  it("no longer claims there is no direct SQLite access", () => {
    expect(readme).not.toContain("No direct SQLite access");
  });

  it("says that changes to Dream Studio go through ds and count only when read back", () => {
    expect(readme).toContain("running the `ds` command");
    expect(readme).toContain("only when a later read shows the change");
  });

  it("states that Dream Command opens Dream Studio's database read-only", () => {
    expect(readme).toContain("opened read-only");
    expect(readme).not.toMatch(/read-write/i);
    expect(readme).toMatch(/Tauri 2/);
  });

  it("describes the six workspace layouts and core panels", () => {
    for (const layout of ["Command", "IDE", "Analytics", "Zen", "Timeline", "Board"]) {
      expect(readme).toContain(layout);
    }
    for (const feature of ["Connections", "Audit view", "Templates", "worktree"]) {
      expect(readme).toContain(feature);
    }
  });

  it("links to Dream Studio", () => {
    expect(readme).toContain("Dream Studio");
  });
});
