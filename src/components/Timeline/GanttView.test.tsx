// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { TimelineRecord } from "../../api/types";
import { GanttView } from "./GanttView";
import { recordedSpans } from "./ganttModel";

afterEach(cleanup);

const at = "2026-12-21T12:00:00Z";
function event(id: string, recordType: string, minute: number, override: Partial<TimelineRecord> = {}): TimelineRecord {
  return {
    id, temporalKind: "actual", source: "dream_studio.business_canonical_events", sourceId: id,
    recordType, at: new Date(Date.parse(at) + minute * 60_000).toISOString(), timePrecision: "instant", ingestedAt: at,
    projectId: "p1", milestoneId: null, workOrderId: "w1", taskId: "t1", correlationId: null, subjectTitle: null,
    ...override
  };
}

describe("recorded Gantt spans", () => {
  it("pairs only source start and completion records for the same task in time order", () => {
    const records = [
      event("done2", "task.completed", 12, { taskId: "t2" }),
      event("start", "task.started", 0),
      event("unrelated", "task.completed", 4, { taskId: "t2" }),
      event("done", "task.completed", 10),
      event("planned", "task.started", 1, { temporalKind: "planned" })
    ];
    expect(recordedSpans(records).map((span) => [span.start.id, span.end.id])).toEqual([["start", "done"]]);
  });

  it("renders a source-derived bar and due-date marker that open the shared inspector", () => {
    const onSelect = vi.fn();
    const records = [event("start", "task.started", 0), event("done", "task.completed", 10), event("due", "milestone_due", 20, {
      temporalKind: "planned", source: "dream_studio.business_milestones", at: "2026-12-22", timePrecision: "day", taskId: null, milestoneId: "m1"
    })];
    render(<GanttView records={records} selectedKey={null} onSelect={onSelect} />);
    expect(screen.getByText(/1 verified span/)).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: /inspect recorded span for task t1/i }));
    expect(onSelect).toHaveBeenCalledWith(records[1]);
    fireEvent.click(screen.getByRole("button", { name: /inspect milestone_due/i }));
    expect(onSelect).toHaveBeenCalledWith(records[2]);
    fireEvent.change(screen.getByRole("slider", { name: "Zoom" }), { target: { value: "3" } });
    expect(screen.getByText("3×")).toBeTruthy();
  });
});
