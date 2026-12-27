// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { WorkspaceModes } from "./WorkspaceModes";

afterEach(cleanup);

describe("WorkspaceModes", () => {
  it("names all six available workspaces", () => {
    const onChange = vi.fn();
    render(<WorkspaceModes mode="command" onChange={onChange} />);
    const group = screen.getByRole("group", { name: "Workspace modes" });
    const buttons = [...group.querySelectorAll("button")];
    expect(buttons.map((button) => button.getAttribute("aria-label"))).toEqual([
      "Open Command Center workspace", "Open Modern IDE workspace", "Open Minimalist Zen workspace",
      "Open Timeline workspace", "Open Board workspace", "Open Analytics workspace"
    ]);
    expect(buttons.map((button) => button.title)).toEqual(["Command Center (Ctrl+Alt+1)", "Modern IDE (Ctrl+Alt+2)", "Minimalist Zen (Ctrl+Alt+3)", "Timeline (Ctrl+Alt+4)", "Board (Ctrl+Alt+5)", "Analytics (Ctrl+Alt+6)"]);
    expect(buttons[0].getAttribute("aria-pressed")).toBe("true");
    for (const name of ["Modern IDE", "Minimalist Zen", "Timeline", "Analytics", "Board"]) fireEvent.click(screen.getByRole("button", { name: `Open ${name} workspace` }));
    expect(onChange.mock.calls.map(([mode]) => mode)).toEqual(["ide", "zen", "timeline", "analytics", "board"]);
  });

});
