import { describe, expect, it } from "vitest";
import { roomQueue } from "./roomQueue";
import type { WorkOrder } from "./types";

const wo = (id: string, over: Partial<WorkOrder> = {}): WorkOrder => ({
  id,
  title: id,
  projectId: "p1",
  state: "draft",
  status: "created",
  nextAction: "",
  updatedAt: "2026-10-19 09:00:00",
  ...over
});

describe("roomQueue", () => {
  it("lists only the project's open work orders, never closed ones", () => {
    const queue = roomQueue(
      [wo("open"), wo("closed", { state: "approved_placeholder" }), wo("other", { projectId: "p2" })],
      "p1"
    );
    expect(queue.items.map((item) => item.id)).toEqual(["open"]);
    expect(queue.total).toBe(1);
    expect(queue.hidden).toBe(0);
  });

  it("caps a very long queue and says how many are hidden", () => {
    const many = Array.from({ length: 30 }, (_, i) => wo(`w${i}`, { updatedAt: `2026-10-${String((i % 28) + 1).padStart(2, "0")} 00:00:00` }));
    const queue = roomQueue([...many, wo("closed", { state: "approved_placeholder" })], "p1", 25);
    expect(queue.items).toHaveLength(25);
    expect(queue.hidden).toBe(5);
    expect(queue.total).toBe(30);
  });

  it("caps at 25 by default", () => {
    const many = Array.from({ length: 40 }, (_, i) => wo(`d${i}`));
    const queue = roomQueue(many, "p1");
    expect(queue.items).toHaveLength(25);
    expect(queue.hidden).toBe(15);
  });

  it("puts the most recently updated work first", () => {
    const queue = roomQueue([wo("old", { updatedAt: "2026-01-01 00:00:00" }), wo("new")], "p1");
    expect(queue.items[0].id).toBe("new");
  });

  it("orders mixed timestamp formats by instant, not by text", () => {
    const queue = roomQueue(
      [wo("iso", { updatedAt: "2026-10-19T09:00:00+00:00" }), wo("space", { updatedAt: "2026-10-19 10:00:00" })],
      "p1"
    );
    expect(queue.items.map((item) => item.id)).toEqual(["space", "iso"]);
  });
});
