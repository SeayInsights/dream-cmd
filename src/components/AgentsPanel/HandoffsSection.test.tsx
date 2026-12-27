// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { CANCELLED_REASON, type Handoff } from "./handoffs";
import { ageWords, HandoffsSection } from "./HandoffsSection";

afterEach(() => cleanup());

const NOW = 10_000_000;
const make = (id: string, status: Handoff["status"], fields: Partial<Handoff> = {}): Handoff => ({
  id, project: "C:\\work", sender_id: "a", target_id: "b", task: `task ${id}`, status, reply: null, failure: null, created_ms: NOW - 3_600_000, updated_ms: NOW - 12 * 60_000, thread_id: null, ...fields
});

function show(handoffs: Handoff[], extra: { onCancel?: (id: string) => void; onRetry?: (id: string) => void } = {}) {
  render(<HandoffsSection handoffs={handoffs} handoffError={null} opened={null} detail={null} agentName={(id) => id} onToggle={() => {}} onRefresh={() => {}} now={NOW} {...extra} />);
}

describe("HandoffsSection controls", () => {
  it("says how long an open hand-off has waited and tells a cancelled one from a failed one", () => {
    show([make("h1", "sent"), make("h2", "failed", { failure: CANCELLED_REASON }), make("h3", "failed", { failure: "the session ended" })]);
    expect(screen.getByText("waiting for its agent for 12 min")).toBeTruthy();
    expect(screen.getByText("cancelled 12 min ago")).toBeTruthy();
    expect(screen.getByText("failed 12 min ago")).toBeTruthy();
    expect(ageWords(NOW - 90_000, NOW)).toBe("1 min");
    expect(ageWords(NOW - 2 * 86_400_000, NOW)).toBe("2 days");
  });

  it("offers Cancel on an open hand-off, Retry on a failed one, and neither on an answered one", () => {
    const onCancel = vi.fn();
    const onRetry = vi.fn();
    show([make("h1", "delivered"), make("h2", "failed"), make("h3", "replied", { reply: "done" })], { onCancel, onRetry });
    expect(screen.getAllByRole("button", { name: /^Cancel hand-off/ }).length).toBe(1);
    expect(screen.getAllByRole("button", { name: /^Retry hand-off/ }).length).toBe(1);
    fireEvent.click(screen.getByRole("button", { name: "Cancel hand-off: task h1" }));
    fireEvent.click(screen.getByRole("button", { name: "Retry hand-off: task h2" }));
    expect(onCancel).toHaveBeenCalledWith("h1");
    expect(onRetry).toHaveBeenCalledWith("h2");
  });

  it("filters by status and says when none matches", () => {
    show([make("h1", "sent"), make("h2", "replied", { reply: "done" })]);
    fireEvent.change(screen.getByLabelText("Filter hand-offs by status"), { target: { value: "failed" } });
    expect(screen.getByText("No hand-off with that status.")).toBeTruthy();
    fireEvent.change(screen.getByLabelText("Filter hand-offs by status"), { target: { value: "open" } });
    expect(screen.queryByText("task h2")).toBeNull();
    expect(screen.getByText("task h1")).toBeTruthy();
  });
});
