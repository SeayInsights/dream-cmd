// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { GraphWorkOrder, WorkOrderGraph } from "../TasksPanel/workOrderGraph";
import { BoardWorkspace } from "./BoardWorkspace";

afterEach(cleanup);

function work(id: string, status: string, milestoneId = "m1", dependsOn: string[] = []): GraphWorkOrder {
  return { id, title: `Work ${id}`, status, workOrderType: "ui_page", milestoneId, sequenceOrder: null,
    blockReason: null, createdAt: "2026-10-01", updatedAt: "2026-10-02", dependsOn };
}

const graph: WorkOrderGraph = {
  route: "/api/dream-command/work-order-graph", projectId: "p1",
  milestones: [{ id: "m1", title: "Foundation", status: "active", orderIndex: 0 }],
  workOrders: [work("ready", "created"), work("waiting", "created", "m1", ["ready"]), work("active", "in_progress")],
  closedWorkOrders: [work("finished", "closed")],
  cancelledWorkOrders: [work("cancelled-a", "cancelled"), work("cancelled-b", "cancelled")],
  tasks: [
    { id: "t1", workOrderId: "ready", title: "Define interface", status: "complete" },
    { id: "t2", workOrderId: "ready", title: "Build interface", status: "pending" },
    { id: "t3", workOrderId: "finished", title: "Verify result", status: "complete" }
  ],
  referenced: [], countsByStatus: [{ status: "cancelled", count: 2 }]
};

describe("BoardWorkspace", () => {
  it("shows real closed work separately from open work and drills from an order to its tasks", async () => {
    const client = { graph: vi.fn(async () => graph) };
    const onOpenChat = vi.fn();
    render(<BoardWorkspace projectId="p1" projectName="Dream Command" client={client} onOpenChat={onOpenChat} />);
    const board = await screen.findByRole("region", { name: "Kanban board" });
    expect(within(board).getByText(/4 work orders · 2 cancelled/)).toBeTruthy();
    const done = board.querySelector('[aria-label="Foundation: Done"]') as HTMLElement;
    expect(within(done).getByRole("button", { name: /Work finished/ })).toBeTruthy();
    expect(within(done).queryByRole("button", { name: /Work active/ })).toBeNull();
    expect(within(done).queryByRole("button", { name: /Work cancelled/ })).toBeNull();
    fireEvent.click(within(board).getByText("Cancelled work orders (2)"));
    fireEvent.click(within(board).getByRole("button", { name: /Work cancelled-a/ }));
    expect(within(board).getByRole("complementary", { name: "Board details" }).textContent).toContain("cancelled");
    fireEvent.click(within(board).getByRole("button", { name: /Work ready/ }));
    const inspector = within(board).getByRole("complementary", { name: "Board details" });
    expect(within(inspector).getByText("Define interface")).toBeTruthy();
    expect(within(inspector).getByText("Build interface")).toBeTruthy();
    expect(within(inspector).getByText("1/2")).toBeTruthy();
    fireEvent.click(within(board).getByRole("button", { name: "Open conversation" }));
    expect(onOpenChat).toHaveBeenCalledOnce();
  });

  it("does not show partial board data as a complete board when the runtime lacks the new read fields", async () => {
    render(<BoardWorkspace projectId="p1" client={{ graph: async () => ({ ...graph, closedWorkOrders: undefined, tasks: undefined }) }} />);
    expect(await screen.findByText(/does not provide complete board data yet/i)).toBeTruthy();
    expect(screen.queryByText(/4 work orders/)).toBeNull();
  });
});
