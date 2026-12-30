// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import type { GraphWorkOrder, WorkOrderGraph } from "../TasksPanel/workOrderGraph";
import { BoardWorkspace } from "./BoardWorkspace";

afterEach(cleanup);

function work(id: string, status: string, milestoneId = "m1", dependsOn: string[] = [], updatedAt = "2026-10-02"): GraphWorkOrder {
  return { id, title: `Work ${id}`, status, workOrderType: "ui_page", milestoneId, sequenceOrder: null,
    blockReason: null, createdAt: "2026-10-01", updatedAt, dependsOn };
}

const graph: WorkOrderGraph = {
  route: "/api/dream-command/work-order-graph", projectId: "p1",
  milestones: [{ id: "m1", title: "Foundation", status: "active", orderIndex: 0 }],
  workOrders: [work("ready", "created"), work("waiting", "created", "m1", ["ready"]), work("active", "in_progress")],
  closedWorkOrders: [work("finished", "closed", "m1", [], new Date().toISOString())],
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
    render(<BoardWorkspace projectId="p1" projectName="Dream Command" client={client} />);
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
    expect(within(board).queryByRole("button", { name: "Open conversation" })).toBeNull();
    // the outline and the details can be resized
    const outline = within(board).getByRole("separator", { name: "Resize the outline" });
    fireEvent.keyDown(outline, { key: "ArrowRight" });
    expect(Number(outline.getAttribute("aria-valuenow"))).toBe(232);
    expect(within(board).getByRole("separator", { name: "Resize the details" })).toBeTruthy();
  });

  it("shows a milestone's five most recently closed work orders in Done, the rest on request, and keeps the true count in the header", async () => {
    const closedAt = (hoursAgo: number) => new Date(Date.now() - hoursAgo * 3_600_000).toISOString();
    const recent = [1, 2, 3, 4, 5].map((n) => ({ ...work(`recent-${n}`, "closed"), closedAt: closedAt(n) }));
    const old = { ...work("ancient", "closed", "m1", [], closedAt(1)), closedAt: "2026-01-05T10:00:00Z" };
    const client = { graph: vi.fn(async () => ({ ...graph, closedWorkOrders: [old, ...recent] })) };
    render(<BoardWorkspace projectId="p1" client={client} />);
    const board = await screen.findByRole("region", { name: "Kanban board" });
    const done = board.querySelector('[aria-label="Foundation: Done"]') as HTMLElement;
    expect(within(done).getByRole("button", { name: /Work recent-1/ })).toBeTruthy();
    expect(within(done).getByRole("button", { name: /Work recent-5/ })).toBeTruthy();
    expect(within(done).queryByRole("button", { name: /Work ancient/ })).toBeNull();
    expect(within(board).getByText("Done (6)")).toBeTruthy();
    fireEvent.click(within(board).getByRole("button", { name: "Show 1 older done" }));
    expect(within(done).getByRole("button", { name: /Work ancient/ })).toBeTruthy();
    fireEvent.click(within(board).getByRole("button", { name: "Hide older done work" }));
    expect(within(done).queryByRole("button", { name: /Work ancient/ })).toBeNull();
  });

  it("filters the board by priority and marks urgent cards, leaving normal ones unmarked", async () => {
    const urgent = { ...work("urgent", "created"), priority: "blocker" };
    const routine = { ...work("routine", "created"), priority: "normal" };
    const client = { graph: vi.fn(async () => ({ ...graph, workOrders: [urgent, routine] })) };
    render(<BoardWorkspace projectId="p1" client={client} />);
    const board = await screen.findByRole("region", { name: "Kanban board" });
    expect(within(within(board).getByRole("button", { name: /Work urgent/ })).getByText("blocker")).toBeTruthy();
    expect(within(within(board).getByRole("button", { name: /Work routine/ })).queryByText("normal")).toBeNull();
    fireEvent.change(within(board).getByRole("combobox", { name: "Priority" }), { target: { value: "blocker" } });
    expect(within(board).queryByRole("button", { name: /Work routine/ })).toBeNull();
    expect(within(board).getByRole("button", { name: /Work urgent/ })).toBeTruthy();
  });

  it("does not show partial board data as a complete board when the runtime lacks the new read fields", async () => {
    render(<BoardWorkspace projectId="p1" client={{ graph: async () => ({ ...graph, closedWorkOrders: undefined, tasks: undefined }) }} />);
    expect(await screen.findByText(/does not provide complete board data yet/i)).toBeTruthy();
    expect(screen.queryByText(/4 work orders/)).toBeNull();
  });

  it("holds an in-progress card out of review until every task is finished", async () => {
    const writer = { transition: vi.fn(async () => ({ status: "in_review" })), change: vi.fn() };
    const client = { graph: vi.fn(async () => graph) };
    render(<BoardWorkspace projectId="p1" client={client} writer={writer} />);
    const card = await screen.findByRole("button", { name: /Work active/ });
    expect(card.textContent).toContain("Held until every task is finished");
    expect(card.getAttribute("draggable")).toBe("false");
    fireEvent.click(card);
    fireEvent.click(screen.getByRole("button", { name: "Move toward Done…" }));
    const dialog = screen.getByRole("dialog", { name: /Move Work active toward Done/ });
    expect(within(dialog).getByText(/stays in progress until every task/i)).toBeTruthy();
    const review = within(dialog).getByRole("button", { name: "Ready for review" }) as HTMLButtonElement;
    expect(review.disabled).toBe(true);
    fireEvent.click(review);
    expect(writer.transition).not.toHaveBeenCalled();
  });

  it("sends an in-progress order to review once every task is finished", async () => {
    const writer = { transition: vi.fn(async () => ({ status: "in_review" })), change: vi.fn() };
    const finished = { ...graph, tasks: [...(graph.tasks ?? []), { id: "t-active", workOrderId: "active", title: "Finish the work", status: "complete" }] };
    render(<BoardWorkspace projectId="p1" client={{ graph: async () => finished }} writer={writer} />);
    fireEvent.click(await screen.findByRole("button", { name: /Work active/ }));
    expect(screen.getByRole("button", { name: /Work active/ }).textContent).not.toContain("Held until every task is finished");
    fireEvent.click(screen.getByRole("button", { name: "Move toward Done…" }));
    fireEvent.click(within(screen.getByRole("dialog")).getByRole("button", { name: "Ready for review" }));
    expect(writer.transition).toHaveBeenCalledWith({ projectId: "p1", workOrderId: "active",
      expectedStatus: "in_progress", expectedUpdatedAt: "2026-10-02", action: "readyForReview" });
  });

  it("requires the user's written reason before closing now and keeps Dream Studio errors visible", async () => {
    const writer = { transition: vi.fn(async () => { throw new Error("Dream Studio blocked the close"); }) };
    render(<BoardWorkspace projectId="p1" client={{ graph: async () => graph }} writer={writer} />);
    fireEvent.click(await screen.findByRole("button", { name: /Work ready/ }));
    fireEvent.click(screen.getByRole("button", { name: "Move toward Done…" }));
    const dialog = screen.getByRole("dialog", { name: /Move Work ready toward Done/ });
    const submit = within(dialog).getByRole("button", { name: "Close now with reason" }) as HTMLButtonElement;
    expect(submit.disabled).toBe(true);
    fireEvent.change(within(dialog).getByRole("textbox", { name: "Why close now?" }), { target: { value: "  Scope replaced by newer work  " } });
    fireEvent.click(submit);
    expect(writer.transition).toHaveBeenCalledWith({ projectId: "p1", workOrderId: "ready",
      expectedStatus: "created", expectedUpdatedAt: "2026-10-02", action: "closeWithReason", reason: "Scope replaced by newer work" });
    expect((await within(dialog).findByRole("alert")).textContent).toContain("Dream Studio blocked the close");
  });

  it("keeps reasoned close disabled when the installed Dream Studio lacks it", async () => {
    const writer = { capabilities: vi.fn(async () => ({ reasonedClose: false })), transition: vi.fn(async () => ({ status: "closed" })) };
    render(<BoardWorkspace projectId="p1" client={{ graph: async () => graph }} writer={writer} />);
    fireEvent.click(await screen.findByRole("button", { name: /Work active/ }));
    fireEvent.click(screen.getByRole("button", { name: "Move toward Done…" }));
    const dialog = screen.getByRole("dialog");
    expect(await within(dialog).findByText(/does not yet support closing with a written reason/)).toBeTruthy();
    expect((within(dialog).getByRole("button", { name: "Close now with reason" }) as HTMLButtonElement).disabled).toBe(true);
    expect(writer.transition).not.toHaveBeenCalled();
  });

  it("keeps keyboard focus in the decision when only Cancel is enabled", async () => {
    const writer = { capabilities: vi.fn(async () => ({ reasonedClose: false, governedBoardChanges: false })), transition: vi.fn() };
    render(<BoardWorkspace projectId="p1" client={{ graph: async () => graph }} writer={writer} />);
    fireEvent.click(await screen.findByRole("button", { name: /Work active/ }));
    fireEvent.click(screen.getByRole("button", { name: "Move toward Done…" }));
    const dialog = screen.getByRole("dialog");
    await within(dialog).findByText(/does not yet support closing with a written reason/);
    const cancel = within(dialog).getByRole("button", { name: "Cancel" });
    cancel.focus();
    fireEvent.keyDown(cancel, { key: "Tab", shiftKey: true });
    expect(document.activeElement).toBe(cancel);
  });

  it("keeps keyboard focus on the decision while its write disables every control", async () => {
    let finish!: (value: { status: string }) => void;
    const writer = { capabilities: vi.fn(async () => ({ reasonedClose: false, governedBoardChanges: true })),
      transition: vi.fn(() => new Promise<{ status: string }>((resolve) => { finish = resolve; })) };
    const finished = { ...graph, tasks: [...(graph.tasks ?? []), { id: "t-active", workOrderId: "active", title: "Finish the work", status: "complete" }] };
    render(<BoardWorkspace projectId="p1" client={{ graph: async () => finished }} writer={writer} />);
    fireEvent.click(await screen.findByRole("button", { name: /Work active/ }));
    fireEvent.click(screen.getByRole("button", { name: "Move toward Done…" }));
    const dialog = screen.getByRole("dialog");
    const review = within(dialog).getByRole("button", { name: "Ready for review" }) as HTMLButtonElement;
    await waitFor(() => expect(review.disabled).toBe(false));
    fireEvent.click(review);
    await waitFor(() => expect(review.disabled).toBe(true));
    fireEvent.keyDown(dialog, { key: "Tab" });
    expect(document.activeElement).toBe(dialog);
    finish({ status: "in_review" });
  });

  it("keeps review disabled when the installed Dream Studio lacks governed Board edits", async () => {
    const writer = { capabilities: vi.fn(async () => ({ reasonedClose: false, governedBoardChanges: false })),
      transition: vi.fn(async () => ({ status: "in_review" })) };
    render(<BoardWorkspace projectId="p1" client={{ graph: async () => graph }} writer={writer} />);
    fireEvent.click(await screen.findByRole("button", { name: /Work active/ }));
    fireEvent.click(screen.getByRole("button", { name: "Move toward Done…" }));
    const dialog = screen.getByRole("dialog");
    expect(await within(dialog).findByText(/governed Board edits to send this work to review/)).toBeTruthy();
    expect((within(dialog).getByRole("button", { name: "Ready for review" }) as HTMLButtonElement).disabled).toBe(true);
    expect(writer.transition).not.toHaveBeenCalled();
  });

  it("opens the same decision when a work order is dragged into Done", async () => {
    render(<BoardWorkspace projectId="p1" client={{ graph: async () => graph }} />);
    const card = await screen.findByRole("button", { name: /Work ready/ });
    const done = document.querySelector('[aria-label="Foundation: Done"]') as HTMLElement;
    let id = "";
    const dataTransfer = { setData: (_type: string, value: string) => { id = value; }, getData: () => id };
    fireEvent.dragStart(card, { dataTransfer });
    fireEvent.drop(done, { dataTransfer });
    expect(screen.getByRole("dialog", { name: /Move Work ready toward Done/ })).toBeTruthy();
  });

  const drag = (card: HTMLElement, cell: HTMLElement) => {
    let id = "";
    const dataTransfer = { setData: (_type: string, value: string) => { id = value; }, getData: () => id };
    fireEvent.dragStart(card, { dataTransfer });
    fireEvent.drop(cell, { dataTransfer });
  };

  it("sends finished in-progress work to review when it is dropped on Review, and says why when a drop is refused", async () => {
    const writer = { transition: vi.fn(async () => ({ status: "in_review" })), change: vi.fn() };
    const finished = { ...graph, tasks: [...(graph.tasks ?? []), { id: "t-active", workOrderId: "active", title: "Finish the work", status: "complete" }] };
    render(<BoardWorkspace projectId="p1" client={{ graph: async () => finished }} writer={writer} />);
    const card = await screen.findByRole("button", { name: /Work active/ });
    drag(card, document.querySelector('[aria-label="Foundation: In Progress"]') as HTMLElement);
    expect(writer.transition).not.toHaveBeenCalled();
    drag(await screen.findByRole("button", { name: /Work ready/ }), document.querySelector('[aria-label="Foundation: In Progress"]') as HTMLElement);
    expect(screen.getByRole("status").textContent).toMatch(/Work ready: Work moves to In Progress when an agent session starts it/);
    drag(card, document.querySelector('[aria-label="Foundation: Review"]') as HTMLElement);
    expect(writer.transition).toHaveBeenCalledWith({ projectId: "p1", workOrderId: "active", expectedStatus: "in_progress", expectedUpdatedAt: "2026-10-02", action: "readyForReview" });
  });

  it("drills from a milestone to its work orders to a task, and back up by the breadcrumb", async () => {
    render(<BoardWorkspace projectId="p1" client={{ graph: async () => graph }} />);
    fireEvent.click(await screen.findByRole("tab", { name: "Milestones" }));
    fireEvent.click(within(screen.getByLabelText("Milestones")).getByRole("button", { name: /Foundation/ }));
    const inspector = screen.getByRole("complementary", { name: "Board details" });
    expect(within(inspector).getByText(/1 of 4 work orders closed/)).toBeTruthy();
    fireEvent.click(within(inspector).getByRole("button", { name: /Work ready/ }));
    expect(within(inspector).getByText("Define interface")).toBeTruthy();
    fireEvent.click(within(inspector).getByRole("button", { name: "Foundation" }));
    expect(within(inspector).getByText(/1 of 4 work orders closed/)).toBeTruthy();
  });

  it("draws the same work as bars over time and opens the same panel from a bar", async () => {
    render(<BoardWorkspace projectId="p1" view="gantt" client={{ graph: async () => graph }} />);
    const bars = await screen.findByRole("group", { name: "Work over time" });
    fireEvent.click(within(bars).getByRole("button", { name: /Work ready/ }));
    expect(within(screen.getByRole("complementary", { name: "Board details" })).getByText("Define interface")).toBeTruthy();
  });

  it("sends order, blocker and dependency edits through the governed write contract", async () => {
    const writer = { transition: vi.fn(), change: vi.fn(async () => ({ status: "in_progress", updatedAt: "new" })) };
    render(<BoardWorkspace projectId="p1" client={{ graph: async () => graph }} writer={writer} />);
    fireEvent.click(await screen.findByRole("button", { name: /Work active/ }));
    const editor = screen.getByRole("region", { name: "Edit work order" });
    fireEvent.change(within(editor).getByRole("spinbutton", { name: "Board order" }), { target: { value: "20" } });
    fireEvent.click(within(editor).getByRole("button", { name: "Save order" }));
    await waitFor(() => expect(writer.change).toHaveBeenCalledWith({ projectId: "p1", workOrderId: "active",
      expectedStatus: "in_progress", expectedUpdatedAt: "2026-10-02", action: "setOrder", value: "20" }));
    fireEvent.change(within(editor).getByRole("textbox", { name: "Block reason" }), { target: { value: "Awaiting review" } });
    fireEvent.click(within(editor).getByRole("button", { name: "Block" }));
    await waitFor(() => expect(writer.change).toHaveBeenCalledWith(expect.objectContaining({ action: "block", value: "Awaiting review" })));
    fireEvent.change(within(editor).getByRole("combobox", { name: "Depends on" }), { target: { value: "ready" } });
    fireEvent.click(within(editor).getByRole("button", { name: "Add dependency" }));
    await waitFor(() => expect(writer.change).toHaveBeenCalledWith(expect.objectContaining({ action: "addDep", value: "ready" })));
  });

  it("recovers a pending authority event before permitting another Board edit", async () => {
    let publicationPending = true;
    const writer = {
      transition: vi.fn(),
      change: vi.fn(async () => ({ status: "in_progress", updatedAt: "next" })),
      pending: vi.fn(async () => publicationPending ? { action: "block" } : null),
      recover: vi.fn(async () => { publicationPending = false; return { status: "in_progress", updatedAt: "next" }; })
    };
    render(<BoardWorkspace projectId="p1" client={{ graph: async () => graph }} writer={writer} />);
    fireEvent.click(await screen.findByRole("button", { name: /Work active/ }));
    const retry = await screen.findByRole("button", { name: "Retry event publication" });
    const editor = screen.getByRole("region", { name: "Edit work order" });
    expect((within(editor).getByRole("button", { name: "Save order" }) as HTMLButtonElement).disabled).toBe(true);
    fireEvent.click(retry);
    await waitFor(() => expect(writer.recover).toHaveBeenCalledWith("p1", "active"));
    await waitFor(() => expect(screen.queryByRole("button", { name: "Retry event publication" })).toBeNull());
    expect(writer.change).not.toHaveBeenCalled();
  });

  it("offers recovery when a failed write left an event pending in Dream Studio", async () => {
    let publicationPending = false;
    const writer = {
      transition: vi.fn(),
      change: vi.fn(async () => { publicationPending = true; throw new Error("Board event publication is pending"); }),
      pending: vi.fn(async () => publicationPending ? { action: "set_order" } : null),
      recover: vi.fn(async () => { publicationPending = false; return { status: "in_progress", updatedAt: "next" }; })
    };
    render(<BoardWorkspace projectId="p1" client={{ graph: async () => graph }} writer={writer} />);
    fireEvent.click(await screen.findByRole("button", { name: /Work active/ }));
    const editor = screen.getByRole("region", { name: "Edit work order" });
    fireEvent.change(within(editor).getByRole("spinbutton", { name: "Board order" }), { target: { value: "4" } });
    const save = within(editor).getByRole("button", { name: "Save order" }) as HTMLButtonElement;
    await waitFor(() => expect(save.disabled).toBe(false));
    fireEvent.click(save);
    expect((await screen.findByRole("alert")).textContent).toContain("publication is pending");
    expect(await screen.findByRole("button", { name: "Retry event publication" })).toBeTruthy();
    expect((within(editor).getByRole("button", { name: "Save order" }) as HTMLButtonElement).disabled).toBe(true);
  });

  it("blocks edits when pending-event state cannot be read until Refresh succeeds", async () => {
    let unavailable = true;
    const writer = {
      transition: vi.fn(), change: vi.fn(),
      pending: vi.fn(async () => { if (unavailable) throw new Error("authority unavailable"); return null; })
    };
    render(<BoardWorkspace projectId="p1" client={{ graph: async () => ({ ...graph, workOrders: graph.workOrders.map((item) => item.id === "active" ? { ...item, status: "blocked" } : item) }) }} writer={writer} />);
    fireEvent.click(await screen.findByRole("button", { name: /Work active/ }));
    expect((await screen.findByRole("alert")).textContent).toContain("authority unavailable");
    const editor = screen.getByRole("region", { name: "Edit work order" });
    expect((within(editor).getByRole("button", { name: "Unblock" }) as HTMLButtonElement).disabled).toBe(true);
    fireEvent.click(screen.getByRole("button", { name: "Move toward Done…" }));
    const dialog = screen.getByRole("dialog");
    expect(within(dialog).getByRole("alert").textContent).toContain("Refresh the Board before editing");
    fireEvent.change(within(dialog).getByRole("textbox", { name: "Why close now?" }), { target: { value: "Superseded" } });
    expect((within(dialog).getByRole("button", { name: "Close now with reason" }) as HTMLButtonElement).disabled).toBe(true);
    fireEvent.click(within(dialog).getByRole("button", { name: "Cancel" }));
    expect(screen.getByRole("alert").textContent).toContain("Refresh the Board before editing");
    unavailable = false;
    fireEvent.click(screen.getByRole("button", { name: "Refresh" }));
    await waitFor(() => expect((within(editor).getByRole("button", { name: "Unblock" }) as HTMLButtonElement).disabled).toBe(false));
    expect(screen.queryByRole("alert")).toBeNull();
    expect(writer.change).not.toHaveBeenCalled();
    expect(writer.transition).not.toHaveBeenCalled();
  });

  it("keeps Board edits unavailable until the installed Dream Studio advertises them", async () => {
    const writer = { capabilities: vi.fn(async () => ({ reasonedClose: false, governedBoardChanges: false })),
      transition: vi.fn(), change: vi.fn() };
    render(<BoardWorkspace projectId="p1" client={{ graph: async () => graph }} writer={writer} />);
    fireEvent.click(await screen.findByRole("button", { name: /Work active/ }));
    const editor = screen.getByRole("region", { name: "Edit work order" });
    expect(await within(editor).findByText(/Install a Dream Studio version with governed Board edits/)).toBeTruthy();
    expect((within(editor).getByRole("button", { name: "Save order" }) as HTMLButtonElement).disabled).toBe(true);
    expect(writer.change).not.toHaveBeenCalled();
  });
});
