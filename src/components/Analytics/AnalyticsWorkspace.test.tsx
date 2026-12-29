// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { AnalyticsReader, AnalyticsResponse, AnalyticsWorkResponse } from "../../api/analytics";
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
  it("shows words on the navigation, how this period moved against the last, and outcomes with a mark and a word", async () => {
    const read = vi.fn(async (_project: string | null, days: number): Promise<AnalyticsResponse> => days === 60
      ? { ...measured, execution: { ...measured.execution, eventCount: 6 } }
      : measured);
    render(<AnalyticsWorkspace reader={{ read, readWork: vi.fn(() => new Promise<AnalyticsWorkResponse>(() => {})) }} projectId="project-1" projectName="One" />);
    expect(screen.getByRole("button", { name: "Costs" }).textContent).toContain("Costs");
    expect(await screen.findByText(/Up 100% vs the previous 30 days/)).toBeTruthy();
    expect(screen.getByText("failed").textContent).toBe("✕ failed");
    expect(screen.getByText("success").textContent).toBe("✓ success");
    expect(read).toHaveBeenLastCalledWith("project-1", 30);
  });

  it("drills into statuses and recorded work without losing its place on range or scope changes", async () => {
    const read = vi.fn(async () => measured);
    const readWork = vi.fn(async (selection: { projectId: string; days: number; milestoneId: string | null; workOrderId: string | null; taskId: string | null }): Promise<AnalyticsWorkResponse> => ({
      schemaVersion: 1, projectId: selection.projectId, from: "2026-12-14", to: "2026-12-21", days: selection.days,
      milestones: [{ id: "m1", title: "Build", status: "active", workOrderCount: 2 }],
      workOrders: selection.milestoneId ? [{ id: "w1", title: "Implement UI", status: "in_review", taskCount: 1 }, { id: "w2", title: "Research", status: "closed", taskCount: 0 }] : [],
      tasks: selection.workOrderId ? [{ id: "t1", title: "Validate keyboard path", status: "complete" }] : [],
      milestonesTruncated: false, workOrdersTruncated: false, tasksTruncated: false,
      attribution: selection.milestoneId ? { executionSource: "execution_events", usageSource: "ai_usage_operational_records",
        executionEventCount: 3, byDay: [{ label: "2026-12-20", count: 3 }], usageRecordCount: selection.taskId ? 0 : 2,
        tokenRecordCount: selection.taskId ? 0 : 1, costRecordCount: 0,
        tokensByVisibility: selection.taskId ? [] : [{ label: "partial", count: 125 }] } : null
    }));
    const { rerender } = render(<AnalyticsWorkspace reader={{ read, readWork }} projectId="project-1" projectName="One" />);
    const milestones = screen.getByRole("group", { name: "Milestones" });
    fireEvent.click(await within(milestones).findByRole("button", { name: /Build active.*2 work orders/ }));
    const orders = screen.getByRole("group", { name: "Work orders" });
    const order = await within(orders).findByRole("button", { name: /Implement UI in review.*1 task/ });
    expect(within(orders).getByRole("button", { name: /Research closed/ })).toBeTruthy();
    fireEvent.click(order);
    const task = await within(screen.getByRole("group", { name: "Tasks" })).findByRole("button", { name: /Validate keyboard path complete/ });
    fireEvent.click(task);
    await waitFor(() => expect(task.getAttribute("aria-pressed")).toBe("true"));
    expect(screen.getByText(/Missing records do not mean zero usage/)).toBeTruthy();
    fireEvent.change(screen.getByRole("combobox", { name: "Range" }), { target: { value: "7" } });
    await waitFor(() => expect(readWork).toHaveBeenLastCalledWith({ projectId: "project-1", days: 7, milestoneId: "m1", workOrderId: "w1", taskId: "t1" }));
    fireEvent.change(screen.getByRole("combobox", { name: "Scope" }), { target: { value: "all" } });
    expect(screen.queryByRole("group", { name: "Milestones" })).toBeNull();
    fireEvent.change(screen.getByRole("combobox", { name: "Scope" }), { target: { value: "project" } });
    await waitFor(() => expect(readWork).toHaveBeenLastCalledWith({ projectId: "project-1", days: 7, milestoneId: "m1", workOrderId: "w1", taskId: "t1" }));
    rerender(<AnalyticsWorkspace reader={{ read, readWork }} projectId="project-2" projectName="Two" />);
    await waitFor(() => expect(readWork).toHaveBeenLastCalledWith({ projectId: "project-2", days: 7, milestoneId: null, workOrderId: null, taskId: null }));
  });

  it("lets the owner return to milestones when a selected item has disappeared", async () => {
    const readWork = vi.fn(async (selection: { projectId: string; days: number; milestoneId: string | null; workOrderId: string | null; taskId: string | null }): Promise<AnalyticsWorkResponse> => {
      if (selection.milestoneId) throw new Error("milestone not found in project");
      return { schemaVersion: 1, projectId: selection.projectId, from: "a", to: "b", days: selection.days,
        milestones: [{ id: "m1", title: "Build", status: "active", workOrderCount: 1 }], workOrders: [], tasks: [],
        milestonesTruncated: false, workOrdersTruncated: false, tasksTruncated: false, attribution: null };
    });
    render(<AnalyticsWorkspace reader={{ read: async () => measured, readWork }} projectId="project-1" />);
    fireEvent.click(await within(screen.getByRole("group", { name: "Milestones" })).findByRole("button", { name: /Build active/ }));
    expect((await screen.findByRole("alert")).textContent).toContain("milestone not found");
    fireEvent.click(screen.getByRole("button", { name: "Show milestones" }));
    await waitFor(() => expect(readWork).toHaveBeenLastCalledWith({ projectId: "project-1", days: 30, milestoneId: null, workOrderId: null, taskId: null }));
    expect(await within(screen.getByRole("group", { name: "Milestones" })).findByRole("button", { name: /Build active/ })).toBeTruthy();
  });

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
