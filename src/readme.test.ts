import { describe, expect, it } from "vitest";
import readme from "../README.md?raw";

describe("README", () => {
  it("no longer claims there is no direct SQLite access", () => {
    expect(readme).not.toContain("No direct SQLite access");
  });

  it("says that changes to Dream Studio go through one write path that is confirmed by reading the write back", () => {
    expect(readme).toContain("one path for such a change (`src-tauri/src/commands/ds_write.rs`)");
    expect(readme).toContain("only when a read-only read of the database shows it");
    expect(readme).toContain("Nothing in the interface can start it yet.");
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
    for (const built of ["file tree", "terminal", "Connections"]) expect(readme).toContain(built);
    expect(readme).not.toContain("Connectors button");
    // the task list, in the words that say what it is and what it is not
    expect(readme).toContain("the Tasks button lists the selected project's open work orders in dependency order");
    expect(readme).toContain("a Review tab that shows what each worktree's branch committed that a base lacks, file by file (read-only, and not a merge)");
    expect(readme).toContain("read-only");
    // the audit page, in the words that say what it shows and that nothing writes to it yet
    expect(readme).toContain("the Audit button shows Dream Command's own hash-chained audit log and says whether its chain holds (nothing writes to it yet, so it is empty)");
    expect(readme).toContain("Agents handles provider setup and Connections handles tool access");
  });

  it("points at the ADRs", () => {
    expect(readme).toContain("docs/adr");
  });
});
