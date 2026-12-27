// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { useRef, useState } from "react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { useModal } from "../../shell/useModal";
import { CommandPalette, filterActions, type PaletteAction } from "./CommandPalette";

afterEach(() => cleanup());

const make = (run = vi.fn()): PaletteAction[] => [
  { id: "board", group: "Workspace", label: "Board", keys: "Ctrl+Alt+5", run },
  { id: "audit", group: "Open", label: "Audit log", run },
  { id: "theme", group: "Window", label: "Change theme (dark, light, system)", run }
];

describe("CommandPalette", () => {
  it("narrows by every word typed, runs the chosen command once and closes first", () => {
    const run = vi.fn();
    const onClose = vi.fn();
    render(<CommandPalette actions={make(run)} onClose={onClose} />);
    const input = screen.getByRole("textbox", { name: "Type a command" });
    fireEvent.change(input, { target: { value: "open audit" } });
    expect(screen.getAllByRole("button", { name: /audit log/i })).toHaveLength(1);
    expect(screen.queryByRole("button", { name: /^Workspace Board/ })).toBeNull();
    fireEvent.keyDown(input, { key: "Enter" });
    expect(run).toHaveBeenCalledTimes(1);
    expect(onClose).toHaveBeenCalledTimes(1);
    fireEvent.change(input, { target: { value: "zzz" } });
    expect(screen.getByText("No command matches that.")).toBeTruthy();
    expect(filterActions(make(), "")).toHaveLength(3);
  });

  it("lists the keyboard shortcuts and goes back", () => {
    render(<CommandPalette actions={make()} onClose={() => {}} />);
    fireEvent.click(screen.getByRole("button", { name: "Keyboard shortcuts" }));
    expect(screen.getByRole("dialog", { name: "Keyboard shortcuts" }).textContent).toContain("Ctrl+K");
    fireEvent.click(screen.getByRole("button", { name: "Back to commands" }));
    expect(screen.getByRole("dialog", { name: "Command palette" })).toBeTruthy();
  });
});

describe("useModal", () => {
  function Host() {
    const [open, setOpen] = useState(false);
    const box = useRef<HTMLDivElement>(null);
    return (
      <div>
        <button type="button" onClick={() => setOpen(true)}>Open it</button>
        {open ? <Inner onClose={() => setOpen(false)} box={box} /> : null}
      </div>
    );
  }
  function Inner({ onClose, box }: { onClose: () => void; box: React.RefObject<HTMLDivElement | null> }) {
    useModal(box, onClose);
    return <div ref={box} tabIndex={-1} role="dialog" aria-label="Test dialog"><button type="button">First</button><button type="button">Last</button></div>;
  }

  it("moves focus in, keeps Tab inside, closes on Escape and gives focus back", () => {
    render(<Host />);
    const opener = screen.getByRole("button", { name: "Open it" });
    opener.focus();
    fireEvent.click(opener);
    const first = screen.getByRole("button", { name: "First" });
    const last = screen.getByRole("button", { name: "Last" });
    expect(document.activeElement).toBe(first);
    last.focus();
    fireEvent.keyDown(last, { key: "Tab" });
    expect(document.activeElement).toBe(first);
    fireEvent.keyDown(first, { key: "Tab", shiftKey: true });
    expect(document.activeElement).toBe(last);
    fireEvent.keyDown(last, { key: "Escape" });
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(document.activeElement).toBe(opener);
  });
});
