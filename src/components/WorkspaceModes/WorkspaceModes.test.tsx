// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { WorkspaceModes } from "./WorkspaceModes";

afterEach(cleanup);

describe("WorkspaceModes", () => {
  it("names each layout for what it does", () => {
    const onChange = vi.fn();
    render(<WorkspaceModes mode="command" onChange={onChange} />);
    const group = screen.getByRole("group", { name: "Workspace modes" });
    const buttons = [...group.querySelectorAll("button")];
    expect(buttons.map((button) => button.getAttribute("aria-label"))).toEqual([
      "Open Command Center workspace", "Open Code & files workspace", "Open Focus chat workspace",
      "Open Plan workspace", "Open Analytics workspace"
    ]);
    expect(buttons.map((button) => button.title)).toEqual(["Command Center (Ctrl+Alt+1)", "Code & files (Ctrl+Alt+2)", "Focus chat (Ctrl+Alt+3)", "Plan (Ctrl+Alt+4)", "Analytics (Ctrl+Alt+5)"]);
    expect(buttons[0].getAttribute("aria-pressed")).toBe("true");
    // the name is on the button as words, not only in a tooltip: the rail shows it when it opens on hover or focus
    expect(buttons.map((button) => button.querySelector(".wm-label")?.textContent)).toEqual(["Command Center", "Code & files", "Focus chat", "Plan", "Analytics"]);
    expect(screen.getByRole("heading", { level: 1 }).textContent).toBe("Command Center");
    for (const name of ["Code & files", "Focus chat", "Analytics", "Plan"]) fireEvent.click(screen.getByRole("button", { name: `Open ${name} workspace` }));
    expect(onChange.mock.calls.map(([mode]) => mode)).toEqual(["ide", "zen", "analytics", "board"]);
  });

});
