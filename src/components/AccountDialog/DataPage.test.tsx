// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { formatBytes, type DiagnosticsClient } from "../../api/diagnostics";
import { DataPage } from "./DataPage";

afterEach(() => cleanup());

describe("DataPage", () => {
  it("shows where the data lives and how big it is, and saves the diagnostics only when asked", async () => {
    const client: DiagnosticsClient = {
      report: vi.fn(async () => ({ app_version: "0.1.0", os: "windows", arch: "x86_64", places: [{ name: "Log", path: "C:\\logs", bytes: 2048, exists: true }, { name: "Hand-offs between agents", path: "C:\\data\\handoffs", bytes: 0, exists: false }] })),
      exportBundle: vi.fn(async () => "C:\\Users\\me\\diag.txt")
    };
    render(<DataPage client={client} />);
    expect(await screen.findByText(/2\.0 KB/)).toBeTruthy();
    expect(screen.getByText(/not created yet/)).toBeTruthy();
    expect(client.exportBundle).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "Save diagnostics to a file" }));
    expect((await screen.findByRole("status")).textContent).toContain("diag.txt");
    expect(formatBytes(1536 * 1024)).toBe("1.5 MB");
  });

  it("says it needs the desktop app when the report cannot be read", async () => {
    const client: DiagnosticsClient = { report: async () => { throw new Error("no tauri"); }, exportBundle: async () => null };
    render(<DataPage client={client} />);
    expect((await screen.findByRole("alert")).textContent).toContain("desktop app");
  });
});
