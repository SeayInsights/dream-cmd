import { describe, expect, it } from "vitest";
import { describeItem } from "./describe";

describe("describeItem", () => {
  it("names a record by its name, result and message, and falls back to cut JSON for a shape it does not know", () => {
    expect(describeItem({ id: "unit", status: "failed", message: "2 tests failed" })).toBe("unit(failed): 2 tests failed");
    expect(describeItem({ gate: "review", result: "waived" })).toBe("review(waived)");
    expect(describeItem("plain")).toBe("plain");
    expect(describeItem({ x: 1 })).toBe('{"x":1}');
    expect(describeItem({ x: "y".repeat(400) }).length).toBe(158);
  });
});
