// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { StatusCue, useStatusCue } from "./StatusCue";

afterEach(() => {
  cleanup();
  vi.useRealTimers();
});

function Probe() {
  const [cue, say] = useStatusCue(2000);
  return (
    <>
      <button onClick={() => say("Saved a.txt")}>save</button>
      <StatusCue text={cue} label="Editor activity" />
    </>
  );
}

describe("StatusCue", () => {
  it("says what was done once and clears itself", () => {
    vi.useFakeTimers();
    render(<Probe />);
    // the live region is there before anything is said, so the first message is announced
    expect(screen.getByRole("status", { name: "Editor activity" }).textContent).toBe("");
    fireEvent.click(screen.getByText("save"));
    expect(screen.getByRole("status", { name: "Editor activity" }).textContent).toBe("Saved a.txt");
    act(() => void vi.advanceTimersByTime(1999));
    expect(screen.getByRole("status", { name: "Editor activity" }).textContent).toBe("Saved a.txt");
    act(() => void vi.advanceTimersByTime(2));
    expect(screen.getByRole("status", { name: "Editor activity" }).textContent).toBe("");
  });

  it("starts the clock again when it is said again, and does not clear the newer words early", () => {
    vi.useFakeTimers();
    render(<Probe />);
    fireEvent.click(screen.getByText("save"));
    act(() => void vi.advanceTimersByTime(1500));
    fireEvent.click(screen.getByText("save"));
    act(() => void vi.advanceTimersByTime(1500));
    expect(screen.getByRole("status", { name: "Editor activity" }).textContent).toBe("Saved a.txt");
    act(() => void vi.advanceTimersByTime(600));
    expect(screen.getByRole("status", { name: "Editor activity" }).textContent).toBe("");
  });
});
