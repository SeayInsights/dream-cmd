import { describe, expect, it } from "vitest";
import readme from "../README.md?raw";

describe("README", () => {
  it("no longer claims there is no direct SQLite access", () => {
    expect(readme).not.toContain("No direct SQLite access");
  });

  it("states that Dream Command only ever opens Dream Studio SQLite read-only", () => {
    expect(readme).toContain("only ever opens it read-only");
    expect(readme).not.toMatch(/read-write/i);
    expect(readme).toMatch(/Tauri/);
    expect(readme).toMatch(/studio\.db/);
  });

  it("does not list as unbuilt the panels the shell now opens, and says what is still missing", () => {
    const unbuilt = readme.match(/Not yet built:([^.]*)\./)?.[1] ?? "";
    for (const built of ["terminal", "editor", "git"]) expect(unbuilt.toLowerCase()).not.toContain(built);
    for (const missing of ["agent sessions", "threads", "approvals", "credential handling"]) expect(unbuilt).toContain(missing);
    for (const built of ["file tree", "terminal", "Connectors"]) expect(readme).toContain(built);
    // the task list, in the words that say what it is and what it is not
    expect(readme).toContain("the Tasks button lists the selected project's open work orders in dependency order");
    expect(readme).toContain("a Review tab that shows what each worktree's branch committed that a base lacks, file by file (read-only, and not a merge)");
    expect(readme).toContain("read-only");
    // the adapter list is profiles with a derived state, and must not be described as a live one
    expect(readme).toContain("not a live one");
  });

  it("points at the ADRs", () => {
    expect(readme).toContain("docs/adr");
  });
});
