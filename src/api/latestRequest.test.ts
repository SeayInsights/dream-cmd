import { describe, expect, it } from "vitest";
import { LatestRequest, type ReadState } from "./latestRequest";

describe("LatestRequest", () => {
  it("invalidates earlier requests when a newer read or folder switch starts", () => {
    const guard = new LatestRequest();
    const first = guard.begin();
    expect(first()).toBe(true);

    const second = guard.begin();
    expect(first()).toBe(false);
    expect(second()).toBe(true);

    guard.invalidate();
    expect(second()).toBe(false);

    const third = guard.begin();
    expect(third()).toBe(true);
    guard.dispose();
    expect(third()).toBe(false);
  });

  it("keeps failed reads distinct from empty results", () => {
    const failed: ReadState<string[]> = { status: "error", error: "permission denied", previous: ["a"] };
    expect(failed.status).toBe("error");
    if (failed.status === "error") {
      expect(failed.error).toBe("permission denied");
      expect(failed.previous).toEqual(["a"]);
    }
  });
});
