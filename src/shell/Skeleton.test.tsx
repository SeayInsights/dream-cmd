// @vitest-environment jsdom
import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { Skeleton } from "./Skeleton";

afterEach(cleanup);

describe("Skeleton", () => {
  it("shows its label and placeholder rows and says it is busy", () => {
    const { container } = render(<Skeleton label="Reading the sessions…" rows={4} />);
    const status = screen.getByRole("status");
    expect(status.getAttribute("aria-busy")).toBe("true");
    expect(status.textContent).toBe("Reading the sessions…");
    const rows = container.querySelectorAll(".skeleton-row");
    expect(rows).toHaveLength(4);
    // the rows are decoration: a screen reader hears the label once, not four empty bars
    expect(container.querySelector(".skeleton-rows")?.getAttribute("aria-hidden")).toBe("true");
  });
});
