import { describe, expect, it } from "vitest";
import { instantOf } from "./time";

describe("instantOf", () => {
  it("reads the space format as UTC and the ISO format with its offset, so they compare as instants", () => {
    expect(instantOf("2026-10-19 10:00:00")).toBeGreaterThan(instantOf("2026-10-19T09:00:00+00:00"));
    expect(instantOf("2026-10-19T11:00:00+00:00")).toBeGreaterThan(instantOf("2026-10-19 10:00:00"));
    expect(instantOf("2026-10-19T12:00:00+02:00")).toBe(instantOf("2026-10-19 10:00:00"));
    expect(instantOf("2026-10-19T10:00:00Z")).toBe(instantOf("2026-10-19 10:00:00"));
  });

  it("sorts empty and unparseable values last", () => {
    expect(instantOf("")).toBeLessThan(instantOf("1970-01-02 00:00:00"));
    expect(instantOf("not a date")).toBeLessThan(instantOf("1970-01-02 00:00:00"));
  });

  it("reads a timestamp with no offset as UTC even when the machine is not in UTC", () => {
    expect(process.env.TZ).toBe("Asia/Tokyo");
    expect(instantOf("2026-10-19 10:00:00")).toBe(Date.UTC(2026, 9, 19, 10, 0, 0));
  });
});
