// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { FakeWorkOrderGraphClient } from "./fakeWorkOrders";
import type { GraphWorkOrder, Referenced, WorkOrderGraph } from "./workOrderGraph";
import { TasksPanel } from "./TasksPanel";

afterEach(() => cleanup());

const settle = () => act(async () => void (await new Promise<void>((resolve) => setTimeout(resolve, 0))));

const wo = (id: string, over: Partial<GraphWorkOrder> = {}): GraphWorkOrder => ({
  id,
  title: `Title ${id}`,
  status: "created",
  workOrderType: "infrastructure",
  milestoneId: "m1",
  sequenceOrder: null,
  blockReason: null,
  createdAt: "2026-10-01 00:00:00",
  updatedAt: "2026-10-19 09:00:00",
  dependsOn: [],
  ...over
});
const ref = (id: string, over: Partial<Referenced> = {}): Referenced => ({ id, title: `Ref ${id}`, status: "closed", projectId: "p1", sameProject: true, exists: true, ...over });
const graph = (workOrders: GraphWorkOrder[], over: Partial<WorkOrderGraph> = {}): WorkOrderGraph => ({
  route: "/x",
  projectId: "p1",
  milestones: [{ id: "m1", title: "Workspace Core", status: "pending", orderIndex: 0 }],
  workOrders,
  referenced: [],
  countsByStatus: [],
  ...over
});

const rows = () => screen.queryAllByRole("listitem").filter((el) => el.hasAttribute("data-work-order"));
const titles = () => rows().map((el) => el.querySelector(".tp-title")?.textContent);

describe("TasksPanel", () => {
  it("says it is reading while it waits, and asks for the project it was given", async () => {
    const client = new FakeWorkOrderGraphClient({ p1: graph([]) });
    const release = client.holdNext();
    render(<TasksPanel projectId="p1" projectName="Dream Command" client={client} />);
    expect(screen.getByRole("status").textContent).toMatch(/reading work orders/i);
    expect(client.calls).toEqual(["p1"]);
    release();
    await settle();
    expect(screen.queryByText(/reading work orders/i)).toBeNull();
  });

  it("names the project in its heading", async () => {
    render(<TasksPanel projectId="p1" projectName="Dream Command" client={new FakeWorkOrderGraphClient({ p1: graph([]) })} />);
    await settle();
    expect(screen.getByRole("heading", { name: /work orders/i }).textContent).toContain("Dream Command");
  });

  it("lists the open work orders in dependency order, each with its title, status as stored and milestone", async () => {
    const client = new FakeWorkOrderGraphClient({
      p1: graph([wo("late", { title: "Second", dependsOn: ["early"], status: "created" }), wo("early", { title: "First", status: "in_progress" })])
    });
    render(<TasksPanel projectId="p1" client={client} />);
    await settle();
    expect(titles()).toEqual(["First", "Second"]);
    const first = rows()[0];
    expect(within(first).getByText("in_progress")).toBeTruthy();
    expect(within(first).getByText(/Workspace Core/)).toBeTruthy();
  });

  it("says what a work order waits on, by title and status, and how many of its dependencies are met", async () => {
    const client = new FakeWorkOrderGraphClient({
      p1: graph([wo("a", { dependsOn: ["b", "done1", "done2"] }), wo("b", { title: "The one it waits on", status: "in_review" })], { referenced: [ref("done1"), ref("done2")] })
    });
    render(<TasksPanel projectId="p1" client={client} />);
    await settle();
    const a = rows().find((r) => r.getAttribute("data-work-order") === "a")!;
    expect(a.textContent).toMatch(/waits on/i);
    expect(a.textContent).toContain("The one it waits on");
    expect(a.textContent).toContain("in_review");
    expect(a.textContent).toMatch(/2 met/);
  });

  it("says a created work order is ready to start when nothing it waits on is open", async () => {
    const client = new FakeWorkOrderGraphClient({ p1: graph([wo("a"), wo("b", { dependsOn: ["a"] })]) });
    render(<TasksPanel projectId="p1" client={client} />);
    await settle();
    const a = rows().find((r) => r.getAttribute("data-work-order") === "a")!;
    const b = rows().find((r) => r.getAttribute("data-work-order") === "b")!;
    expect(a.querySelector(".tp-ready")?.textContent).toBe("Ready to start");
    expect(b.textContent).not.toMatch(/\bready\b/i);
  });

  it("does not say a work order that is under way or blocked is ready to start: its status says where it is", async () => {
    const client = new FakeWorkOrderGraphClient({
      p1: graph([wo("a", { status: "in_progress" }), wo("b", { status: "in_review" }), wo("c", { status: "blocked", blockReason: "waiting on review" })])
    });
    render(<TasksPanel projectId="p1" client={client} />);
    await settle();
    for (const row of rows()) {
      expect(row.textContent, row.getAttribute("data-work-order")!).not.toMatch(/\bready\b/i);
      expect(row.querySelector(".tp-ready")).toBeNull();
    }
    expect(screen.getByRole("status", { name: /summary/i }).textContent).toMatch(/0 ready to start/);
  });

  it("says how many of a ready row's dependencies are already met, and how many a waiting row's are", async () => {
    const client = new FakeWorkOrderGraphClient({
      p1: graph([wo("ready", { dependsOn: ["d1", "d2"] }), wo("waits", { dependsOn: ["d1", "open"] }), wo("open", { status: "in_progress" })], { referenced: [ref("d1"), ref("d2")] })
    });
    render(<TasksPanel projectId="p1" client={client} />);
    await settle();
    const byId = (id: string) => rows().find((r) => r.getAttribute("data-work-order") === id)!;
    expect(byId("ready").querySelector(".tp-ready")?.textContent).toBe("Ready to start · 2 met");
    expect(byId("waits").textContent).toMatch(/· 1 met/);
  });

  it("says a work order that depends on itself waits on itself", async () => {
    const client = new FakeWorkOrderGraphClient({ p1: graph([wo("a", { dependsOn: ["a"] })]) });
    render(<TasksPanel projectId="p1" client={client} />);
    await settle();
    expect(rows()[0].textContent).toContain("Waits on: itself");
  });

  it("says what each kind of dependency that is not met is: cancelled, in another project, not found", async () => {
    const client = new FakeWorkOrderGraphClient({
      p1: graph([wo("a", { dependsOn: ["gone", "far", "ghost-0000-1111"] })], {
        referenced: [
          ref("gone", { status: "cancelled", title: "Dropped one" }),
          ref("far", { status: "in_progress", sameProject: false, projectId: "p2", title: "Elsewhere" }),
          ref("ghost-0000-1111", { exists: false, title: "", status: "", projectId: "", sameProject: false })
        ]
      })
    });
    render(<TasksPanel projectId="p1" client={client} />);
    await settle();
    const text = rows()[0].textContent!;
    expect(text).toContain("Dropped one");
    expect(text).toMatch(/cancelled/);
    expect(text).toContain("Elsewhere");
    expect(text).toMatch(/another project/i);
    expect(text).toMatch(/not found/i);
    expect(text).toContain("ghost-00");
  });

  it("shows the reason a blocked work order was given, as stored", async () => {
    const client = new FakeWorkOrderGraphClient({ p1: graph([wo("a", { status: "blocked", blockReason: "waiting on review" })]) });
    render(<TasksPanel projectId="p1" client={client} />);
    await settle();
    expect(rows()[0].textContent).toContain("waiting on review");
  });

  it("flags a dependency loop, and work stuck behind one, in words", async () => {
    const client = new FakeWorkOrderGraphClient({
      p1: graph([wo("x", { dependsOn: ["y"] }), wo("y", { dependsOn: ["x"] }), wo("after", { dependsOn: ["x"] }), wo("fine")])
    });
    render(<TasksPanel projectId="p1" client={client} />);
    await settle();
    const byId = (id: string) => rows().find((r) => r.getAttribute("data-work-order") === id)!;
    expect(byId("x").textContent).toMatch(/dependency loop/i);
    expect(byId("y").textContent).toMatch(/dependency loop/i);
    expect(byId("after").textContent).toMatch(/behind a dependency loop/i);
    expect(byId("fine").textContent).not.toMatch(/loop/i);
    expect(screen.getByRole("status", { name: /summary/i }).textContent).toMatch(/2 in a dependency loop/);
  });

  it("summarises how many are open, ready and waiting, and what it is not listing", async () => {
    const client = new FakeWorkOrderGraphClient({
      p1: graph([wo("a"), wo("b", { dependsOn: ["a"] }), wo("c")], { countsByStatus: [{ status: "closed", count: 737 }, { status: "cancelled", count: 54 }, { status: "created", count: 3 }] })
    });
    render(<TasksPanel projectId="p1" client={client} />);
    await settle();
    const summary = screen.getByRole("status", { name: /summary/i }).textContent!;
    expect(summary).toMatch(/3 open/);
    expect(summary).toMatch(/2 ready to start/);
    expect(summary).toMatch(/1 waiting/);
    expect(summary).toMatch(/by status: created 3/);
    expect(summary).toMatch(/not listed/i);
    expect(summary).toMatch(/737 closed/);
    expect(summary).toMatch(/54 cancelled/);
  });

  it("gives the open work orders by status as stored, the most first and then by name, so the numbers add up", async () => {
    const client = new FakeWorkOrderGraphClient({
      p1: graph([wo("a", { status: "created" }), wo("b", { status: "created" }), wo("c", { status: "in_progress" }), wo("d", { status: "in_progress" }), wo("e", { status: "in_progress" }), wo("f", { status: "blocked" }), wo("g", { status: "in_review" })])
    });
    render(<TasksPanel projectId="p1" client={client} />);
    await settle();
    expect(screen.getByRole("status", { name: /summary/i }).textContent).toContain("by status: in_progress 3, created 2, blocked 1, in_review 1");
  });

  it("says there is nothing open, with what is not listed, instead of an empty page", async () => {
    const client = new FakeWorkOrderGraphClient({ p1: graph([], { countsByStatus: [{ status: "closed", count: 12 }] }) });
    render(<TasksPanel projectId="p1" client={client} />);
    await settle();
    expect(screen.getByText(/no open work orders/i)).toBeTruthy();
    expect(screen.getByRole("status", { name: /summary/i }).textContent).toMatch(/12 closed/);
    expect(screen.queryByRole("list", { name: /open work orders/i })).toBeNull();
  });

  it("shows why it could not read, and no list, when the first read fails", async () => {
    const client = new FakeWorkOrderGraphClient({ p1: new Error("no such table: work_order_dependencies") });
    render(<TasksPanel projectId="p1" client={client} />);
    await settle();
    expect(screen.getByRole("alert").textContent).toContain("no such table: work_order_dependencies");
    expect(screen.queryByRole("list", { name: /open work orders/i })).toBeNull();
    expect(screen.queryByText(/no open work orders/i)).toBeNull();
  });

  it("reads again when Refresh is pressed, and shows the new list", async () => {
    const client = new FakeWorkOrderGraphClient({ p1: graph([wo("a", { title: "Before" })]) });
    render(<TasksPanel projectId="p1" client={client} />);
    await settle();
    expect(titles()).toEqual(["Before"]);
    client.set("p1", graph([wo("a", { title: "After" })]));
    fireEvent.click(screen.getByRole("button", { name: /refresh/i }));
    await settle();
    expect(client.calls).toEqual(["p1", "p1"]);
    expect(titles()).toEqual(["After"]);
  });

  it("keeps the last list, marked out of date, with the reason, when a refresh fails", async () => {
    const client = new FakeWorkOrderGraphClient({ p1: graph([wo("a", { title: "Last known" })]) });
    render(<TasksPanel projectId="p1" client={client} />);
    await settle();
    client.set("p1", new Error("database is locked"));
    fireEvent.click(screen.getByRole("button", { name: /refresh/i }));
    await settle();
    expect(titles()).toEqual(["Last known"]);
    expect(screen.getByRole("alert").textContent).toContain("database is locked");
    expect(screen.getByRole("alert").textContent).toMatch(/out of date/i);
  });

  it("keeps the last list while a refresh is under way, and says it is refreshing", async () => {
    const client = new FakeWorkOrderGraphClient({ p1: graph([wo("a", { title: "Shown" })]) });
    render(<TasksPanel projectId="p1" client={client} />);
    await settle();
    const release = client.holdNext();
    fireEvent.click(screen.getByRole("button", { name: /refresh/i }));
    await settle();
    expect(titles()).toEqual(["Shown"]);
    expect(screen.getByRole("status", { name: /reading/i }).textContent).toMatch(/refreshing/i);
    release();
    await settle();
    expect(screen.queryByText(/refreshing/i)).toBeNull();
  });

  it("clears the list and reads the new project when the project changes", async () => {
    const client = new FakeWorkOrderGraphClient({ p1: graph([wo("a", { title: "In one" })]), p2: graph([wo("b", { title: "In two" })], { projectId: "p2" }) });
    const { rerender } = render(<TasksPanel projectId="p1" client={client} />);
    await settle();
    expect(titles()).toEqual(["In one"]);
    const release = client.holdNext();
    rerender(<TasksPanel projectId="p2" client={client} />);
    await settle();
    expect(titles(), "nothing of the other project is shown while this one is read").toEqual([]);
    release();
    await settle();
    expect(titles()).toEqual(["In two"]);
    expect(client.calls).toEqual(["p1", "p2"]);
  });

  it("ignores a slow answer for a project the owner has already left", async () => {
    const client = new FakeWorkOrderGraphClient({ p1: graph([wo("a", { title: "Old project" })]), p2: graph([wo("b", { title: "New project" })], { projectId: "p2" }) });
    const slow = client.holdNext();
    const { rerender } = render(<TasksPanel projectId="p1" client={client} />);
    await settle();
    rerender(<TasksPanel projectId="p2" client={client} />);
    await settle();
    expect(titles()).toEqual(["New project"]);
    slow();
    await settle();
    expect(titles(), "the late answer for p1 must not replace p2's list").toEqual(["New project"]);
  });

  it("does not stop saying it is reading the new project because a late answer for the old one arrived", async () => {
    const client = new FakeWorkOrderGraphClient({ p1: graph([wo("a")]), p2: graph([wo("b", { title: "New project" })], { projectId: "p2" }) });
    const slowOld = client.holdNext();
    const { rerender } = render(<TasksPanel projectId="p1" client={client} />);
    await settle();
    const slowNew = client.holdNext();
    rerender(<TasksPanel projectId="p2" client={client} />);
    await settle();
    expect(screen.getByRole("status", { name: /reading/i }).textContent).toMatch(/reading work orders/i);
    slowOld();
    await settle();
    expect(screen.getByRole("status", { name: /reading/i }).textContent, "p2 is still being read").toMatch(/reading work orders/i);
    expect(titles()).toEqual([]);
    slowNew();
    await settle();
    expect(titles()).toEqual(["New project"]);
    expect(screen.queryByRole("status", { name: /reading/i })).toBeNull();
  });

  it("does not stop saying it is reading the new project because a late FAILURE for the old one arrived", async () => {
    const client = new FakeWorkOrderGraphClient({ p1: new Error("late failure"), p2: graph([wo("b", { title: "New project" })], { projectId: "p2" }) });
    const slowOld = client.holdNext();
    const { rerender } = render(<TasksPanel projectId="p1" client={client} />);
    await settle();
    const slowNew = client.holdNext();
    rerender(<TasksPanel projectId="p2" client={client} />);
    await settle();
    slowOld();
    await settle();
    expect(screen.getByRole("status", { name: /reading/i }).textContent, "p2 is still being read").toMatch(/reading work orders/i);
    expect(screen.queryByRole("alert")).toBeNull();
    slowNew();
    await settle();
    expect(titles()).toEqual(["New project"]);
  });

  it("does not show one project's failure to someone who has moved to another project", async () => {
    const client = new FakeWorkOrderGraphClient({ p1: new Error("p1 failed"), p2: graph([wo("b")], { projectId: "p2" }) });
    const { rerender } = render(<TasksPanel projectId="p1" client={client} />);
    await settle();
    expect(screen.getByRole("alert").textContent).toContain("p1 failed");
    client.holdNext();
    rerender(<TasksPanel projectId="p2" client={client} />);
    await settle();
    expect(screen.queryByRole("alert"), "p2 is being read; p1's failure is not its failure").toBeNull();
  });

  it("clears an earlier failure when a refresh succeeds", async () => {
    const client = new FakeWorkOrderGraphClient({ p1: new Error("down for a moment") });
    render(<TasksPanel projectId="p1" client={client} />);
    await settle();
    expect(screen.getByRole("alert")).toBeTruthy();
    client.set("p1", graph([wo("a", { title: "Back" })]));
    fireEvent.click(screen.getByRole("button", { name: /refresh/i }));
    await settle();
    expect(screen.queryByRole("alert")).toBeNull();
    expect(titles()).toEqual(["Back"]);
  });

  it("cannot be refreshed again while a read is under way", async () => {
    const client = new FakeWorkOrderGraphClient({ p1: graph([wo("a")]) });
    const release = client.holdNext();
    render(<TasksPanel projectId="p1" client={client} />);
    await settle();
    expect((screen.getByRole("button", { name: /refresh/i }) as HTMLButtonElement).disabled).toBe(true);
    release();
    await settle();
    expect((screen.getByRole("button", { name: /refresh/i }) as HTMLButtonElement).disabled).toBe(false);
  });

  it("ignores a slow failure for a project the owner has already left", async () => {
    const client = new FakeWorkOrderGraphClient({ p1: new Error("late failure"), p2: graph([wo("b", { title: "New project" })], { projectId: "p2" }) });
    const slow = client.holdNext();
    const { rerender } = render(<TasksPanel projectId="p1" client={client} />);
    await settle();
    rerender(<TasksPanel projectId="p2" client={client} />);
    await settle();
    slow();
    await settle();
    expect(screen.queryByRole("alert")).toBeNull();
    expect(titles()).toEqual(["New project"]);
  });

  it("asks for nothing, and says no project is selected, when there is none", async () => {
    const client = new FakeWorkOrderGraphClient();
    render(<TasksPanel projectId={null} client={client} />);
    await settle();
    expect(screen.getByText(/no project selected/i)).toBeTruthy();
    expect(client.calls).toEqual([]);
    expect(screen.queryByRole("button", { name: /refresh/i })).toBeNull();
  });

  it("shows a title as text, never as markup", async () => {
    const client = new FakeWorkOrderGraphClient({ p1: graph([wo("a", { title: '<img src=x onerror="alert(1)"> & <b>bold</b>', blockReason: "<script>x</script>", status: "blocked" })]) });
    const { container } = render(<TasksPanel projectId="p1" client={client} />);
    await settle();
    expect(container.querySelector("img")).toBeNull();
    expect(container.querySelector("script")).toBeNull();
    expect(container.querySelector("b")).toBeNull();
    expect(titles()[0]).toBe('<img src=x onerror="alert(1)"> & <b>bold</b>');
  });

  it("lists three hundred open work orders", async () => {
    const many = Array.from({ length: 300 }, (_, i) => wo(`w${String(i).padStart(3, "0")}`, { dependsOn: i % 3 === 0 || i === 0 ? [] : [`w${String(i - 1).padStart(3, "0")}`] }));
    const client = new FakeWorkOrderGraphClient({ p1: graph(many) });
    render(<TasksPanel projectId="p1" client={client} />);
    await settle();
    expect(rows()).toHaveLength(300);
  });

  it("is a labelled list the keyboard and a screen reader can read in order", async () => {
    const client = new FakeWorkOrderGraphClient({ p1: graph([wo("a"), wo("b")]) });
    render(<TasksPanel projectId="p1" client={client} />);
    await settle();
    const list = screen.getByRole("list", { name: /open work orders/i });
    expect(list.tagName).toBe("OL");
    expect(within(list).getAllByRole("listitem")).toHaveLength(2);
  });
});
