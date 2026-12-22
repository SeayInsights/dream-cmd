// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { AnalyticsReader, AnalyticsResponse } from "../../api/analytics";
import { AnalyticsWorkspace } from "./AnalyticsWorkspace";

afterEach(cleanup);

const measured: AnalyticsResponse = {
  schemaVersion: 1,
  scope: { projectId: "project-1", from: "2026-11-22", to: "2026-12-21", days: 30 },
  execution: { source: "execution_events", eventCount: 4, byDay: [{ label: "2026-12-20", count: 4 }], byType: [{ label: "agent_started", count: 4 }], byOutcome: [{ label: "success", count: 3 }, { label: "failed", count: 1 }] },
  usage: { source: "ai_usage_operational_records", recordCount: 5, tokenRecordCount: 3, costRecordCount: 2,
    tokens: [{ provider: "provider-a", modelId: "model-1", billingMode: "metered", visibility: "exact", totalTokens: 1200, recordCount: 3 }],
    costs: [
      { currency: "USD", billingMode: "metered", visibility: "provider_reported", source: "provider", amount: "1.25000000", recordCount: 1 },
      { currency: "EUR", billingMode: "subscription", visibility: "estimated", source: "allocation", amount: "0.50000000", recordCount: 1 }
    ] }
};

describe("AnalyticsWorkspace", () => {
  it("reads a bounded project window and keeps provenance and missing coverage visible", async () => {
    const read = vi.fn(async () => measured);
    render(<AnalyticsWorkspace reader={{ read }} projectId="project-1" projectName="One" />);
    await screen.findByText("Events by day");
    expect(read).toHaveBeenCalledWith("project-1", 30);
    expect(screen.getByRole("img", { name: /2026-12-20: 4/ })).toBeTruthy();
    expect(screen.getByText("1.25000000 USD")).toBeTruthy();
    expect(screen.getByText("0.50000000 EUR")).toBeTruthy();
    expect(screen.getByText(/not a billed total/i)).toBeTruthy();
    expect(screen.getByText(/Missing measurements are not zero usage/i)).toBeTruthy();
    fireEvent.change(screen.getByRole("combobox", { name: "Scope" }), { target: { value: "all" } });
    await waitFor(() => expect(read).toHaveBeenLastCalledWith(null, 30));
    fireEvent.change(screen.getByRole("combobox", { name: "Range" }), { target: { value: "7" } });
    await waitFor(() => expect(read).toHaveBeenLastCalledWith(null, 7));
  });

  it("distinguishes an unavailable reader from an empty measured result", async () => {
    const { rerender } = render(<AnalyticsWorkspace reader={null} projectId={null} />);
    expect(screen.getByRole("status").textContent).toMatch(/no Analytics reader/i);
    const read = vi.fn(async () => ({ ...measured, execution: { ...measured.execution, eventCount: 0, byDay: [], byType: [], byOutcome: [] }, usage: { ...measured.usage, recordCount: 0, tokenRecordCount: 0, costRecordCount: 0, tokens: [], costs: [] } }));
    rerender(<AnalyticsWorkspace reader={{ read } as AnalyticsReader} projectId={null} />);
    await screen.findByText("No token measurements in this range.");
    expect(screen.getAllByText("No recorded events in this range.").length).toBe(3);
    expect(screen.queryByText(/no Analytics reader/i)).toBeNull();
  });

  it("shows a failed read without stale measurements", async () => {
    const reader = { read: vi.fn(async () => measured) };
    const { rerender } = render(<AnalyticsWorkspace reader={reader} projectId="project-1" />);
    await screen.findByText("1.25000000 USD");
    const failing = { read: vi.fn(async () => { throw new Error("source unavailable"); }) };
    rerender(<AnalyticsWorkspace reader={failing} projectId="project-1" />);
    expect((await screen.findByRole("alert")).textContent).toMatch(/source unavailable/);
    expect(screen.queryByText("1.25000000 USD")).toBeNull();
  });
});
