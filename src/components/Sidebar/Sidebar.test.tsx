// @vitest-environment jsdom
import { cleanup, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it } from "vitest";
import { Sidebar } from "./Sidebar";

afterEach(() => cleanup());

describe("Sidebar", () => {
  it("shows Main as the place the owner is in", () => {
    render(<Sidebar />);
    expect(screen.getByRole("button", { name: /^main$/i }).getAttribute("aria-current")).toBe("page");
  });

  it("says why there are no threads, and lists none", () => {
    render(<Sidebar />);
    const threads = screen.getByRole("region", { name: /^threads$/i });
    expect(threads.textContent).toMatch(/no threads/i);
    expect(threads.textContent).toMatch(/conversation store/i);
    expect(threads.querySelectorAll("li")).toHaveLength(0);
  });

  it("says why there are no members, and lists none, rather than showing a presence it does not have", () => {
    render(<Sidebar />);
    const members = screen.getByRole("region", { name: /^members$/i });
    expect(members.textContent).toMatch(/no agents/i);
    expect(members.textContent).toMatch(/session supervisor/i);
    expect(members.querySelectorAll("li")).toHaveLength(0);
  });
});
