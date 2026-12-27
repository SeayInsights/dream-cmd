// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { EmptyState } from "./EmptyState";

afterEach(cleanup);

describe("EmptyState", () => {
  it("shows the message and calls the action when pressed", () => {
    const retry = vi.fn();
    render(<EmptyState kind="error" message="Project status could not be loaded." cause="database is locked" action={{ label: "Retry", onClick: retry }} />);
    expect(screen.getByRole("alert").textContent).toContain("Project status could not be loaded.");
    expect(screen.getByText("database is locked")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Retry" }));
    expect(retry).toHaveBeenCalledTimes(1);
  });

  it("is a quiet status, not an alert, when nothing is wrong, and has no button when there is nothing to do", () => {
    render(<EmptyState message="Nothing needs you." />);
    expect(screen.getByRole("status").textContent).toBe("Nothing needs you.");
    expect(screen.queryByRole("alert")).toBeNull();
    expect(screen.queryByRole("button")).toBeNull();
  });
});
