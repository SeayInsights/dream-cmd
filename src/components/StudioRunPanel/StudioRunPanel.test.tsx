// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { StudioRunPanel } from "./StudioRunPanel";
import type { VerifiedRunClient } from "./verifiedRun";

afterEach(() => cleanup());

describe("StudioRunPanel", () => {
  it("falls back cleanly when Dream Studio verified-run is absent or unsupported", async () => {
    const client: VerifiedRunClient = {
      capabilities: vi.fn(async () => ({
        available: false,
        supported: false,
        interface_version: 2,
        reason: "Dream Studio is not installed",
        data: null,
      })),
      list: vi.fn(async () => []),
      show: vi.fn(async () => ({})),
      start: vi.fn(async () => ({})),
      approve: vi.fn(async () => ({})),
      promote: vi.fn(async () => ({})),
    };
    render(<StudioRunPanel folder="C:/repo" client={client} />);
    await waitFor(() => {
      expect(screen.getByText("Dream Studio verified runs unavailable")).toBeTruthy();
    });
    expect(screen.getByText("Native Dream Command sessions remain available.")).toBeTruthy();
  });

  it("shows coverage gaps, lists/inspects runs, waives gates, and promotes passing runs through Dream Studio", async () => {
    const client: VerifiedRunClient = {
      capabilities: vi.fn(async () => ({
        available: true,
        supported: true,
        interface_version: 2,
        reason: null,
        data: {
          coverage_gaps: ["Codex adapter unavailable"],
          providers: { claude: "ready", codex: "not yet" },
          providers_not_implemented: { codex: "no adapter yet" },
        },
      })),
      list: vi.fn(async () => [{ run_id: "run-1", status: "finished", verdict: "fail" }]),
      show: vi.fn(async () => ({ run_id: "run-1", status: "finished", verdict: "fail", head_hash: "abc123", waivable_gates: ["lint"], checks: [{ id: "unit", status: "failed", message: "2 tests failed" }] })),
      start: vi.fn(async () => ({ run_id: "run-2", status: "running", verdict: null })),
      approve: vi.fn(async () => ({ run_id: "run-1", status: "finished", verdict: "pass", head_hash: "abc123" })),
      promote: vi.fn(async () => ({ run_id: "run-1", status: "promoted", verdict: "pass" })),
    };

    render(<StudioRunPanel folder="C:/repo" client={client} />);
    await waitFor(() => {
      expect(screen.getByText("Codex adapter unavailable")).toBeTruthy();
    });

    fireEvent.click(screen.getByRole("button", { name: /run-1/i }));
    await waitFor(() => {
      expect(screen.getByText(/Run run-1 \(fail\)/)).toBeTruthy();
    });
    expect((screen.getByRole("button", { name: "Promote via Studio" }) as HTMLButtonElement).disabled).toBe(true);

    // The provider is a pick from what Dream Studio supports, and the gate is a button, not typed text.
    const providerOptions = Array.from((screen.getByLabelText("Provider") as HTMLSelectElement).options).map((o) => o.value);
    expect(providerOptions).toEqual(["claude"]);
    expect(screen.getByText("unit(failed): 2 tests failed")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Waive" }));
    expect(client.approve).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "Waive lint" }));
    await waitFor(() => {
      expect(screen.getByText(/Run run-1 \(pass\)/)).toBeTruthy();
    });
    expect((screen.getByRole("button", { name: "Promote via Studio" }) as HTMLButtonElement).disabled).toBe(false);

    fireEvent.click(screen.getByRole("button", { name: "Promote via Studio" }));
    await waitFor(() => {
      expect(client.promote).toHaveBeenCalledWith("run-1", "abc123");
    expect(client.approve).toHaveBeenCalledWith("run-1", "lint", "abc123");
    });
  });
});
