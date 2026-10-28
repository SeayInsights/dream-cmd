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

  it("points at the ADRs", () => {
    expect(readme).toContain("docs/adr");
  });
});
