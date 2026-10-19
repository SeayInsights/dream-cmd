import { describe, expect, it } from "vitest";
import readme from "../README.md?raw";

describe("README", () => {
  it("no longer claims there is no direct SQLite access", () => {
    expect(readme).not.toContain("No direct SQLite access");
  });

  it("states that Dream Command reads Dream Studio SQLite read-only through the Rust core", () => {
    expect(readme).toMatch(/read-only/i);
    expect(readme).toMatch(/Tauri/);
    expect(readme).toMatch(/studio\.db/);
  });

  it("points at the ADRs", () => {
    expect(readme).toContain("docs/adr");
  });
});
