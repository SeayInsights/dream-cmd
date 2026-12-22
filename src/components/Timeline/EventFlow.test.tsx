// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { TimelineRecord } from "../../api/types";
import { EventFlow } from "./EventFlow";

afterEach(cleanup);

const record = (id: string, override: Partial<TimelineRecord> = {}): TimelineRecord => ({
  id,
  temporalKind: "actual",
  source: "dream_studio.business_canonical_events",
  sourceId: id,
  recordType: "task.started",
  at: "2026-12-21T10:00:00Z",
  timePrecision: "instant",
  ingestedAt: "2026-12-21T10:01:00Z",
  projectId: "p1",
  milestoneId: "m1",
  workOrderId: "w1",
  taskId: "t1",
  correlationId: "corr-1",
  subjectTitle: "Define contract",
  ...override
});

describe("EventFlow", () => {
  it("plots source-linked lanes, shared correlation and the current time with selectable markers", () => {
    const now = Date.now();
    const onSelect = vi.fn();
    const records = [
      record("start", { at: new Date(now - 60_000).toISOString() }),
      record("finish", { recordType: "task.completed", at: new Date(now + 60_000).toISOString(), taskId: "t2", subjectTitle: "Implement contract" }),
      record("due", { temporalKind: "planned", source: "dream_studio.business_milestones", recordType: "milestone_due", at: new Date(now + 86_400_000).toISOString().slice(0, 10), timePrecision: "day", taskId: null, workOrderId: null, correlationId: null, subjectTitle: "Release due" })
    ];
    render(<EventFlow records={records} from={new Date(now - 3_600_000).toISOString()} to={new Date(now + 2 * 86_400_000).toISOString()} selectedKey={null} onSelect={onSelect} />);
    expect(screen.getByText(/3 plotted records across 3 source-linked lanes/)).toBeTruthy();
    expect(screen.getByText(/1 shared-correlation links/)).toBeTruthy();
    expect(screen.getByText("Define contract")).toBeTruthy();
    expect(screen.getByText("Release due")).toBeTruthy();
    expect(screen.getByText("Now")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: /inspect task.started/i }));
    expect(onSelect).toHaveBeenCalledWith(records[0]);
    fireEvent.change(screen.getByRole("slider", { name: "Zoom" }), { target: { value: "3" } });
    expect(screen.getByText("3×")).toBeTruthy();
  });

  it("bounds the chart and says what remains in the Event Log", () => {
    const records = Array.from({ length: 245 }, (_, index) => record(`event-${index}`, { correlationId: null }));
    render(<EventFlow records={records} selectedKey={null} onSelect={vi.fn()} />);
    expect(screen.getByText(/240 plotted records/)).toBeTruthy();
    expect(screen.getByText(/5 loaded records are outside this bounded plot/)).toBeTruthy();
    expect(screen.getAllByRole("button", { name: /inspect task.started/i })).toHaveLength(240);
  });
});
