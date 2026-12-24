// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { WorkspaceModes } from "./WorkspaceModes";

afterEach(cleanup);

describe("WorkspaceModes", () => {
  it("names all six available workspaces", () => {
    const onChange = vi.fn();
    render(<WorkspaceModes mode="command" defaultMode="command" onChange={onChange} onSetDefault={vi.fn()} />);
    const group = screen.getByRole("group", { name: "Workspace modes" });
    const buttons = [...group.querySelectorAll("button")];
    expect(buttons.map((button) => button.getAttribute("aria-label"))).toEqual([
      "Open Command Center workspace", "Open Modern IDE workspace", "Open Analytics workspace",
      "Open Minimalist Zen workspace", "Open Timeline workspace", "Open Board workspace"
    ]);
    expect(buttons.map((button) => button.title)).toEqual(["Command Center", "Modern IDE", "Analytics", "Minimalist Zen", "Timeline", "Board"]);
    expect(buttons[0].getAttribute("aria-pressed")).toBe("true");
    for (const name of ["Modern IDE", "Minimalist Zen", "Timeline", "Analytics", "Board"]) fireEvent.click(screen.getByRole("button", { name: `Open ${name} workspace` }));
    expect(onChange.mock.calls.map(([mode]) => mode)).toEqual(["ide", "zen", "timeline", "analytics", "board"]);
  });

  it("does not offer a default-workspace star", () => {
    render(<WorkspaceModes mode="ide" defaultMode="command" onChange={vi.fn()} onSetDefault={vi.fn()} />);
    expect(screen.queryByRole("button", { name: /default workspace/i })).toBeNull();
  });

  it("announces a failed preference save without a default-workspace star", () => {
    render(
      <WorkspaceModes
        mode="ide"
        defaultMode="command"
        saveError="Could not save the default workspace. Try again."
        onChange={vi.fn()}
        onSetDefault={vi.fn()}
      />
    );
    expect(screen.getByRole("alert").textContent).toMatch(/could not save/i);
    expect(screen.queryByRole("button", { name: /default workspace/i })).toBeNull();
  });
});
