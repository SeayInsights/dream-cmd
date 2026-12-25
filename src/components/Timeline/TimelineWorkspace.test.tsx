// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { DreamCommandTimelineResponse, TimelineRecord } from "../../api/types";
import { TimelineWorkspace } from "./TimelineWorkspace";

afterEach(cleanup);

const event = (id: string, projectId: string | null): TimelineRecord => ({
  id,
  temporalKind: "actual",
  source: "dream_studio.business_canonical_events",
  sourceId: id,
  recordType: "task.started",
  at: "2026-12-21T10:00:00Z",
  timePrecision: "instant",
  ingestedAt: "2026-12-21T10:01:00Z",
  projectId,
  milestoneId: null,
  workOrderId: null,
  taskId: null,
  correlationId: null,
  subjectTitle: null
});

const page = (records: TimelineRecord[], nextCursor: { at: string; id: string } | null = null): DreamCommandTimelineResponse => ({
  route: "/api/dream-command/timeline/v1",
  version: 1,
  records,
  nextCursor,
  sources: [
    { id: "dream_studio.business_canonical_events", status: "available", note: "Recorded events." },
    { id: "git.commits", status: "not_connected", note: "Repository not selected." }
  ]
});

describe("TimelineWorkspace", () => {
  it("reads the selected project in a bounded window and pages without duplicating records", async () => {
    const getTimeline = vi.fn()
      .mockResolvedValueOnce(page([event("first", "p1")], { at: "2026-12-21T10:00:00Z", id: "first" }))
      .mockResolvedValueOnce(page([event("first", "p1"), event("older", "p1")]));
    render(<TimelineWorkspace client={{ getTimeline }} projectId="p1" projectName="One" />);
    await screen.findByRole("button", { name: /inspect task.started/i });
    expect(getTimeline.mock.calls[0][0]).toMatchObject({ projectId: "p1", limit: 100 });
    expect(getTimeline.mock.calls[0][0].from).toMatch(/Z$/);
    expect(getTimeline.mock.calls[0][0].to).toMatch(/Z$/);
    fireEvent.click(screen.getByRole("button", { name: "Load older records" }));
    await waitFor(() => expect(getTimeline).toHaveBeenCalledTimes(2));
    expect(getTimeline.mock.calls[1][0].cursor).toEqual({ at: "2026-12-21T10:00:00Z", id: "first" });
    fireEvent.click(screen.getByRole("button", { name: "Event Log" }));
    await screen.findByText("older");
    expect(screen.getAllByText("first")).toHaveLength(1);
    expect(screen.getByText(/1 available, 1 unavailable/)).toBeTruthy();
  });

  it("switches to all projects and rejects an invalid custom range before reading", async () => {
    const getTimeline = vi.fn().mockResolvedValue(page([event("one", "p1")]));
    render(<TimelineWorkspace client={{ getTimeline }} projectId="p1" projectName="One" />);
    await screen.findByRole("button", { name: /inspect task.started/i });
    fireEvent.change(screen.getByRole("combobox", { name: "Scope" }), { target: { value: "all" } });
    await waitFor(() => expect(getTimeline).toHaveBeenCalledTimes(2));
    expect(getTimeline.mock.calls[1][0].projectId).toBeUndefined();
    fireEvent.change(screen.getByRole("combobox", { name: "Range" }), { target: { value: "custom" } });
    fireEvent.change(screen.getByLabelText("From"), { target: { value: "2026-12-22T12:00" } });
    const callsBeforeInvalidWindow = getTimeline.mock.calls.length;
    fireEvent.change(screen.getByLabelText("To"), { target: { value: "2026-12-21T12:00" } });
    expect(screen.getByRole("alert").textContent).toMatch(/Set From to a time before To/i);
    expect(getTimeline).toHaveBeenCalledTimes(callsBeforeInvalidWindow);
  });

  it("shows unavailable source coverage instead of inventing events", async () => {
    const getTimeline = vi.fn().mockResolvedValue({ ...page([]), sources: [{ id: "fixture", status: "not_connected", note: "No live Timeline records." }] });
    render(<TimelineWorkspace client={{ getTimeline }} projectId={null} />);
    expect(await screen.findByText(/no live timeline source is connected/i)).toBeTruthy();
    expect(getTimeline.mock.calls[0][0].projectId).toBeUndefined();
    expect(screen.getByText(/0 available, 1 unavailable/)).toBeTruthy();
  });

  it("does not let an old project response replace a newer scope", async () => {
    let resolveFirst!: (value: DreamCommandTimelineResponse) => void;
    const first = new Promise<DreamCommandTimelineResponse>((resolve) => { resolveFirst = resolve; });
    const getTimeline = vi.fn().mockImplementation((query: { projectId?: string }) =>
      query.projectId === "p1" ? first : Promise.resolve(page([event("second", "p2")]))
    );
    const { rerender } = render(<TimelineWorkspace client={{ getTimeline }} projectId="p1" projectName="One" />);
    expect(getTimeline).toHaveBeenCalledTimes(1);
    rerender(<TimelineWorkspace client={{ getTimeline }} projectId="p2" projectName="Two" />);
    await screen.findByRole("button", { name: /inspect task.started/i });
    await act(async () => { resolveFirst(page([event("first", "p1")])); });
    fireEvent.click(screen.getByRole("button", { name: "Event Log" }));
    expect(screen.getByText("second")).toBeTruthy();
    expect(screen.queryByText("first")).toBeNull();
  });
});
