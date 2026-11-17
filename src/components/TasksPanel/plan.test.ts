import { describe, expect, it } from "vitest";
import type { GraphWorkOrder, Referenced, WorkOrderGraph } from "./workOrderGraph";
import { planWorkOrders } from "./plan";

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
  milestones: [
    { id: "m1", title: "First", status: "pending", orderIndex: 0 },
    { id: "m2", title: "Second", status: "pending", orderIndex: 1 }
  ],
  workOrders,
  referenced: [],
  countsByStatus: [],
  ...over
});
const ids = (g: WorkOrderGraph) => planWorkOrders(g).rows.map((r) => r.id);

describe("planWorkOrders: the order", () => {
  it("puts independent work orders in milestone order, then sequence, then when they were created, then id: Dream Studio's queue order up to ties", () => {
    const g = graph([
      wo("e", { milestoneId: "m2", sequenceOrder: 10 }),
      wo("d", { milestoneId: "m1", sequenceOrder: null, createdAt: "2026-10-03 00:00:00" }),
      wo("c", { milestoneId: "m1", sequenceOrder: null, createdAt: "2026-10-02 00:00:00" }),
      wo("b", { milestoneId: "m1", sequenceOrder: 20 }),
      wo("a", { milestoneId: "m1", sequenceOrder: 10 }),
      wo("f", { milestoneId: "m1", sequenceOrder: null, createdAt: "2026-10-02 00:00:00" })
    ]);
    // m1 first: seq 10 (a), seq 20 (b), then no sequence by created time (c and f at the same time, by id; d later); then m2
    expect(ids(g)).toEqual(["a", "b", "c", "f", "d", "e"]);
  });

  it("puts a work order in a milestone with no order after every ordered milestone, as Dream Studio's queue does", () => {
    const g = graph([wo("a", { milestoneId: "mu" }), wo("b", { milestoneId: "m2" }), wo("c", { milestoneId: "m1" })]);
    g.milestones.push({ id: "mu", title: "Unordered", status: "pending", orderIndex: null });
    expect(ids(g)).toEqual(["c", "b", "a"]);
  });

  it("does not put the title into the order: the earlier created comes first whatever the titles say", () => {
    const g = graph([wo("a", { title: "Z last alphabetically", createdAt: "2026-10-01 00:00:00" }), wo("b", { title: "A first alphabetically", createdAt: "2026-10-02 00:00:00" })]);
    expect(ids(g)).toEqual(["a", "b"]);
  });

  it("compares the creation times as text, as Dream Studio's own SQL does, and puts none first", () => {
    const g = graph([wo("late", { createdAt: "2026-10-05 00:00:00" }), wo("none", { createdAt: "" }), wo("early", { createdAt: "2026-10-01 00:00:00" })]);
    expect(ids(g)).toEqual(["none", "early", "late"]);
  });

  it("breaks a tie in everything else by id, however the input is ordered", () => {
    const same = (id: string) => wo(id, { title: "Same", sequenceOrder: 5, milestoneId: "m1", createdAt: "2026-10-01 00:00:00" });
    expect(ids(graph([same("b"), same("a"), same("c")]))).toEqual(["a", "b", "c"]);
    expect(ids(graph([same("c"), same("b"), same("a")]))).toEqual(["a", "b", "c"]);
  });

  it("puts a work order that names no known milestone after every milestone", () => {
    const g = graph([wo("a", { milestoneId: "" }), wo("b", { milestoneId: "nope" }), wo("c", { milestoneId: "m2" })]);
    expect(ids(g)).toEqual(["c", "a", "b"]);
  });

  it("puts a work order after the open work order it waits on, whatever their milestones and sequence say", () => {
    const g = graph([wo("late", { milestoneId: "m1", sequenceOrder: 1, dependsOn: ["early"] }), wo("early", { milestoneId: "m2", sequenceOrder: 99 })]);
    expect(ids(g)).toEqual(["early", "late"]);
  });

  it("orders a chain and a diamond so that every work order follows everything it waits on", () => {
    const g = graph([
      wo("d", { dependsOn: ["b", "c"], sequenceOrder: 1 }),
      wo("c", { dependsOn: ["a"], sequenceOrder: 2 }),
      wo("b", { dependsOn: ["a"], sequenceOrder: 3 }),
      wo("a", { sequenceOrder: 4 })
    ]);
    const order = ids(g);
    expect(order[0]).toBe("a");
    expect(order[3]).toBe("d");
    expect(order.indexOf("a")).toBeLessThan(order.indexOf("b"));
    expect(order.indexOf("a")).toBeLessThan(order.indexOf("c"));
    expect(order.slice(1, 3)).toEqual(["c", "b"]); // between the two it waits on, the sequence decides
  });

  it("places each work order as early as its sequence allows once what it waits on is placed, not in layers", () => {
    // x1 -> x2; y has no dependency but a later sequence than x1 and an earlier one than x2: y comes between
    const g = graph([wo("x2", { sequenceOrder: 1, dependsOn: ["x1"] }), wo("y", { sequenceOrder: 15 }), wo("x1", { sequenceOrder: 10 })]);
    expect(ids(g)).toEqual(["x1", "x2", "y"]);
  });

  it("gives the same order however the input is shuffled", () => {
    const list = [wo("a", { dependsOn: ["c"] }), wo("b", { sequenceOrder: 5 }), wo("c", { sequenceOrder: 9 }), wo("d", { dependsOn: ["a", "b"] }), wo("e", { milestoneId: "m2" })];
    const expected = ids(graph(list));
    for (const shuffled of [[...list].reverse(), [list[2], list[4], list[0], list[3], list[1]], [list[3], list[1], list[4], list[2], list[0]]]) {
      expect(ids(graph(shuffled))).toEqual(expected);
    }
  });

  it("orders five hundred work orders in a chain quickly", () => {
    const list = Array.from({ length: 500 }, (_, i) => wo(`w${String(i).padStart(3, "0")}`, { dependsOn: i === 0 ? [] : [`w${String(i - 1).padStart(3, "0")}`], sequenceOrder: 500 - i }));
    const started = Date.now();
    const order = ids(graph(list));
    expect(Date.now() - started).toBeLessThan(1000);
    expect(order).toEqual(list.map((w) => w.id));
  });
});

describe("planWorkOrders: what each waits on", () => {
  it("counts a closed dependency as met, and lists it as met", () => {
    const g = graph([wo("a", { dependsOn: ["done"] })], { referenced: [ref("done", { status: "closed" })] });
    const [row] = planWorkOrders(g).rows;
    expect(row.waitingOn).toEqual([{ id: "done", title: "Ref done", status: "closed", kind: "closed", satisfied: true }]);
    expect(row.unsatisfied).toBe(0);
    expect(row.ready).toBe(true); // created, and the one thing it waits on is closed
  });

  it("counts an open dependency in the list as not met, with its title and status", () => {
    const g = graph([wo("a", { dependsOn: ["b"] }), wo("b", { status: "in_progress", title: "Doing b" })]);
    const row = planWorkOrders(g).rows.find((r) => r.id === "a")!;
    expect(row.waitingOn).toEqual([{ id: "b", title: "Doing b", status: "in_progress", kind: "open", satisfied: false }]);
    expect(row.unsatisfied).toBe(1);
    expect(row.ready).toBe(false);
  });

  it("does not count a cancelled or deleted dependency as met, and says what it is", () => {
    const g = graph([wo("a", { dependsOn: ["c", "d"] })], { referenced: [ref("c", { status: "cancelled" }), ref("d", { status: "deleted" })] });
    const row = planWorkOrders(g).rows[0];
    expect(row.waitingOn.map((w) => [w.id, w.kind, w.satisfied])).toEqual([["c", "cancelled", false], ["d", "deleted", false]]);
    expect(row.unsatisfied).toBe(2);
  });

  it("says a dependency on work in another project is that, met only if it is closed", () => {
    const g = graph([wo("a", { dependsOn: ["far", "farDone"] })], {
      referenced: [ref("far", { status: "in_progress", projectId: "p2", sameProject: false }), ref("farDone", { status: "closed", projectId: "p2", sameProject: false })]
    });
    const row = planWorkOrders(g).rows[0];
    expect(row.waitingOn.map((w) => [w.id, w.kind, w.satisfied])).toEqual([["far", "other-project", false], ["farDone", "closed", true]]);
    expect(row.unsatisfied).toBe(1);
  });

  it("says a dependency on an id with no work order behind it is missing, with no title, and not met", () => {
    const g = graph([wo("a", { dependsOn: ["ghost"] })], { referenced: [ref("ghost", { exists: false, title: "", status: "", projectId: "", sameProject: false })] });
    const [row] = planWorkOrders(g).rows;
    expect(row.waitingOn).toEqual([{ id: "ghost", title: null, status: null, kind: "missing", satisfied: false }]);
    expect(row.ready).toBe(false);
  });

  it("says a dependency that points at itself is that, not met, and a loop", () => {
    const g = graph([wo("a", { dependsOn: ["a"] })]);
    const [row] = planWorkOrders(g).rows;
    expect(row.waitingOn.map((w) => [w.id, w.kind, w.satisfied])).toEqual([["a", "self", false]]);
    expect(row.inCycle).toBe(true);
    expect(row.ready).toBe(false);
  });

  it("is ready to start when it is created and nothing it waits on is open: Dream Studio's own definition of the next work order", () => {
    const g = graph([wo("a"), wo("b", { dependsOn: ["a"] })]);
    const rows = planWorkOrders(g).rows;
    expect(rows.find((r) => r.id === "a")!.ready).toBe(true);
    expect(rows.find((r) => r.id === "b")!.ready).toBe(false);
  });

  it("is not ready to start once it is under way or blocked, whatever it waits on: the status says where it is", () => {
    for (const status of ["in_progress", "in_review", "pushed", "ci_issues", "blocked"]) {
      const g = graph([wo("a", { status })]);
      const [row] = planWorkOrders(g).rows;
      expect(row.ready, status).toBe(false);
      expect(row.unsatisfied, status).toBe(0);
    }
  });

  it("is ready to start only if every dependency is closed: one cancelled, deleted, missing or in another project stops it", () => {
    const only = (kind: Partial<Referenced>) => planWorkOrders(graph([wo("a", { dependsOn: ["d"] })], { referenced: [ref("d", kind)] })).rows[0].ready;
    expect(only({ status: "closed" })).toBe(true);
    expect(only({ status: "cancelled" })).toBe(false);
    expect(only({ status: "deleted" })).toBe(false);
    expect(only({ status: "in_progress", sameProject: false, projectId: "p2" })).toBe(false);
    expect(only({ exists: false, title: "", status: "", projectId: "", sameProject: false })).toBe(false);
  });

  it("does not order by a dependency on work outside the list: it only says it waits", () => {
    const g = graph([wo("a", { sequenceOrder: 1, dependsOn: ["far"] }), wo("b", { sequenceOrder: 2 })], { referenced: [ref("far", { status: "in_progress", sameProject: false, projectId: "p2" })] });
    expect(ids(g)).toEqual(["a", "b"]);
  });

  it("names the milestone by its title, or none when the milestone is not known", () => {
    const g = graph([wo("a", { milestoneId: "m2" }), wo("b", { milestoneId: "zz" }), wo("c", { milestoneId: "" })]);
    const m = Object.fromEntries(planWorkOrders(g).rows.map((r) => [r.id, r.milestoneTitle]));
    expect(m).toEqual({ a: "Second", b: null, c: null });
  });

  it("carries the status, type, sequence, block reason and time as stored", () => {
    const g = graph([wo("a", { status: "blocked", blockReason: "waiting on review", sequenceOrder: 30, workOrderType: "ui_page", updatedAt: "2026-10-01 00:00:00" })]);
    const [row] = planWorkOrders(g).rows;
    expect(row).toMatchObject({ status: "blocked", blockReason: "waiting on review", sequenceOrder: 30, workOrderType: "ui_page", updatedAt: "2026-10-01 00:00:00" });
  });
});

describe("planWorkOrders: loops", () => {
  it("flags the members of a loop, and puts them after the work that is not in one, in the usual order among themselves", () => {
    const g = graph([wo("loopB", { dependsOn: ["loopA"], sequenceOrder: 1 }), wo("loopA", { dependsOn: ["loopB"], sequenceOrder: 2 }), wo("free", { sequenceOrder: 99 })]);
    const rows = planWorkOrders(g).rows;
    expect(rows.map((r) => r.id)).toEqual(["free", "loopB", "loopA"]);
    expect(rows.map((r) => r.inCycle)).toEqual([false, true, true]);
  });

  it("flags work stuck behind a loop as behind it, not as in it, and places it after the loop", () => {
    const g = graph([wo("after", { dependsOn: ["x"], sequenceOrder: 1 }), wo("x", { dependsOn: ["y"] }), wo("y", { dependsOn: ["x"] }), wo("later", { dependsOn: ["after"], sequenceOrder: 2 })]);
    const rows = planWorkOrders(g).rows;
    const byId = Object.fromEntries(rows.map((r) => [r.id, r]));
    expect([byId.x.inCycle, byId.y.inCycle, byId.after.inCycle, byId.later.inCycle]).toEqual([true, true, false, false]);
    expect([byId.x.behindCycle, byId.after.behindCycle, byId.later.behindCycle]).toEqual([false, true, true]);
    const order = rows.map((r) => r.id);
    expect(Math.max(order.indexOf("x"), order.indexOf("y"))).toBeLessThan(order.indexOf("after"));
    expect(order.indexOf("after")).toBeLessThan(order.indexOf("later"));
  });

  it("finds a long loop and a second separate loop", () => {
    const g = graph([wo("a", { dependsOn: ["c"] }), wo("b", { dependsOn: ["a"] }), wo("c", { dependsOn: ["b"] }), wo("p", { dependsOn: ["q"] }), wo("q", { dependsOn: ["p"] }), wo("ok")]);
    const rows = planWorkOrders(g).rows;
    expect(rows.filter((r) => r.inCycle).map((r) => r.id).sort()).toEqual(["a", "b", "c", "p", "q"]);
    expect(rows[0].id).toBe("ok");
  });

  it("never drops a work order: every one in comes out, loop or not", () => {
    const g = graph([wo("a", { dependsOn: ["a"] }), wo("b", { dependsOn: ["c"] }), wo("c", { dependsOn: ["b"] }), wo("d", { dependsOn: ["b"] }), wo("e")]);
    expect(ids(g).sort()).toEqual(["a", "b", "c", "d", "e"]);
  });
});

describe("planWorkOrders: the summary", () => {
  it("counts the open ones, how many are ready, how many wait, and how many are in a loop", () => {
    const g = graph([wo("a"), wo("b", { dependsOn: ["a"] }), wo("c", { dependsOn: ["done"] }), wo("l1", { dependsOn: ["l2"] }), wo("l2", { dependsOn: ["l1"] })], { referenced: [ref("done")] });
    const s = planWorkOrders(g).summary;
    expect([s.open, s.ready, s.waiting, s.inCycle]).toEqual([5, 2, 3, 2]);
  });

  it("does not count a work order that is already under way as ready to start, nor as waiting when nothing is open before it", () => {
    const g = graph([wo("a", { status: "created" }), wo("b", { status: "in_progress" }), wo("c", { status: "in_review" }), wo("d", { status: "blocked" }), wo("e", { status: "created", dependsOn: ["a"] })]);
    const s = planWorkOrders(g).summary;
    expect([s.open, s.ready, s.waiting]).toEqual([5, 1, 1]);
  });

  it("counts the open ones by status as stored", () => {
    const g = graph([wo("a", { status: "created" }), wo("b", { status: "created" }), wo("c", { status: "blocked" }), wo("d", { status: "in_review" })]);
    expect(planWorkOrders(g).summary.byStatus).toEqual({ created: 2, blocked: 1, in_review: 1 });
  });

  it("reports the work orders it does not list, by status, from the counts it was given, leaving out the open ones", () => {
    const g = graph([wo("a")], { countsByStatus: [{ status: "cancelled", count: 54 }, { status: "closed", count: 737 }, { status: "created", count: 1 }, { status: "deleted", count: 0 }] });
    expect(planWorkOrders(g).summary.notListed).toEqual([{ status: "cancelled", count: 54 }, { status: "closed", count: 737 }]);
  });

  it("is all zero for a project with nothing open", () => {
    const s = planWorkOrders(graph([])).summary;
    expect([s.open, s.ready, s.waiting, s.inCycle]).toEqual([0, 0, 0, 0]);
    expect(planWorkOrders(graph([])).rows).toEqual([]);
  });
});
