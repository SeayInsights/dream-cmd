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
      "Open Timeline workspace", "Open Board workspace", "Open Analytics workspace"
    ]);
    expect(buttons.map((button) => button.title)).toEqual(["Command Center (Ctrl+Alt+1)", "Code & files (Ctrl+Alt+2)", "Focus chat (Ctrl+Alt+3)", "Timeline (Ctrl+Alt+4)", "Board (Ctrl+Alt+5)", "Analytics (Ctrl+Alt+6)"]);
    expect(buttons[0].getAttribute("aria-pressed")).toBe("true");
    // the name is on the button as words, not only in a tooltip: the rail shows it when it opens on hover or focus
    expect(buttons.map((button) => button.querySelector(".wm-label")?.textContent)).toEqual(["Command Center", "Code & files", "Focus chat", "Timeline", "Board", "Analytics"]);
    expect(screen.getByRole("heading", { level: 1 }).textContent).toBe("Command Center");
    for (const name of ["Code & files", "Focus chat", "Timeline", "Analytics", "Board"]) fireEvent.click(screen.getByRole("button", { name: `Open ${name} workspace` }));
    expect(onChange.mock.calls.map(([mode]) => mode)).toEqual(["ide", "zen", "timeline", "analytics", "board"]);
  });

});
