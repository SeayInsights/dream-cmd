// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { UndoStrip, useUndo } from "./UndoStrip";

function Harness({ commit }: { commit: () => void }) {
  const undo = useUndo(8000);
  return (
    <div>
      <ul>{["alpha", "beta"].filter((name) => !undo.isHeld(name)).map((name) => <li key={name}>{name}</li>)}</ul>
      <button type="button" onClick={() => undo.defer("alpha", "Removed alpha.", commit)}>remove alpha</button>
      <UndoStrip undo={undo} />
    </div>
  );
}

describe("UndoStrip", () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => {
    cleanup();
    vi.useRealTimers();
  });

  it("restores what was removed when Undo is pressed and goes away when the time is up", () => {
    const commit = vi.fn();
    render(<Harness commit={commit} />);
    fireEvent.click(screen.getByRole("button", { name: "remove alpha" }));
    expect(screen.queryByText("alpha")).toBeNull();
    expect(screen.getByRole("status", { name: "Undo" }).textContent).toContain("Removed alpha.");

    fireEvent.click(screen.getByRole("button", { name: "Undo" }));
    expect(screen.getByText("alpha")).toBeTruthy();
    act(() => void vi.advanceTimersByTime(9000));
    expect(commit).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole("button", { name: "remove alpha" }));
    act(() => void vi.advanceTimersByTime(7999));
    expect(commit).not.toHaveBeenCalled();
    act(() => void vi.advanceTimersByTime(2));
    expect(commit).toHaveBeenCalledTimes(1);
    expect(screen.getByRole("status", { name: "Undo" }).textContent).toBe("");
  });

  it("finishes the removal when the panel is left, so the owner's choice is not lost", () => {
    const commit = vi.fn();
    const view = render(<Harness commit={commit} />);
    fireEvent.click(screen.getByRole("button", { name: "remove alpha" }));
    view.unmount();
    expect(commit).toHaveBeenCalledTimes(1);
  });
});
