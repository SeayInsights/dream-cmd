// @vitest-environment jsdom
import { useState } from "react";
import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { TimelineRecord } from "../../api/types";
import { EventLog } from "./EventLog";
import { timelineRecordKey } from "./record";
import { RecordInspector, type TimelineProjectLink } from "./RecordInspector";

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

function LogHarness({ records, projects = [], onOpenProject, onOpenTasks }: {
  records: TimelineRecord[];
  projects?: TimelineProjectLink[];
  onOpenProject?: (projectId: string) => void;
  onOpenTasks?: (projectId: string) => void;
}) {
  const [selected, setSelected] = useState<TimelineRecord | null>(null);
  return (
    <div className="timeline-investigation">
      <EventLog records={records} nextCursor={null} loadingMore={false} onLoadMore={vi.fn()} projects={projects} selectedKey={selected ? timelineRecordKey(selected) : null} onSelect={setSelected} />
      <RecordInspector record={selected} projects={projects} onOpenProject={onOpenProject} onOpenTasks={onOpenTasks} />
    </div>
  );
}

describe("EventLog", () => {
  it("filters loaded records, inspects provenance and navigates only to a known project", () => {
    const onOpenProject = vi.fn();
    const onOpenTasks = vi.fn();
    render(
      <LogHarness
        records={[record("event-1"), record("due-1", {
          temporalKind: "planned",
          source: "dream_studio.business_milestones",
          recordType: "milestone_due",
          at: "2026-12-25",
          timePrecision: "day",
          ingestedAt: null,
          taskId: null,
          workOrderId: null,
          correlationId: null,
          subjectTitle: "Release"
        })]}
        projects={[{ id: "p1", name: "One" }]}
        onOpenProject={onOpenProject}
        onOpenTasks={onOpenTasks}
      />
    );
    const table = screen.getByRole("table", { name: /loaded timeline records/i });
    expect(within(table).getAllByRole("row")).toHaveLength(3);
    fireEvent.change(screen.getByRole("combobox", { name: "Kind" }), { target: { value: "planned" } });
    expect(within(table).getAllByRole("row")).toHaveLength(2);
    expect(within(table).getByText("Calendar day")).toBeTruthy();
    fireEvent.change(screen.getByRole("combobox", { name: "Kind" }), { target: { value: "all" } });
    fireEvent.change(screen.getByLabelText("Search loaded records"), { target: { value: "corr-1" } });
    expect(within(table).getAllByRole("row")).toHaveLength(2);
    fireEvent.click(within(table).getByRole("button", { name: "Define contract" }));
    const inspector = screen.getByRole("complementary", { name: "Timeline record details" });
    expect(inspector.textContent).toContain("corr-1");
    expect(inspector.textContent).toContain("dream_studio.business_canonical_events");
    fireEvent.click(within(inspector).getByRole("button", { name: "Open project: One" }));
    fireEvent.click(within(inspector).getByRole("button", { name: "Open project work orders" }));
    expect(onOpenProject).toHaveBeenCalledWith("p1");
    expect(onOpenTasks).toHaveBeenCalledWith("p1");
  });

  it("shows an unknown project as an identifier without a false navigation action", () => {
    render(<LogHarness records={[record("event-2", { projectId: "missing" })]} projects={[{ id: "p1", name: "One" }]} onOpenProject={vi.fn()} />);
    fireEvent.click(screen.getByRole("button", { name: "Define contract" }));
    expect(screen.getByRole("complementary", { name: "Timeline record details" }).textContent).toContain("missing");
    expect(screen.queryByRole("button", { name: /open project/i })).toBeNull();
  });

  it("caps rendered rows while keeping older loaded matches available on demand", () => {
    const records = Array.from({ length: 205 }, (_, index) => record(`event-${index}`, { subjectTitle: `Event ${index}` }));
    render(<LogHarness records={records} />);
    expect(screen.getAllByRole("row")).toHaveLength(201);
    fireEvent.click(screen.getByRole("button", { name: "Show more loaded matches" }));
    expect(screen.getAllByRole("row")).toHaveLength(206);
  });
});
