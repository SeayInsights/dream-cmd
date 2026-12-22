// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { WorkspaceModes } from "./WorkspaceModes";

afterEach(cleanup);

describe("WorkspaceModes", () => {
  it("names all five available workspaces", () => {
    const onChange = vi.fn();
    render(<WorkspaceModes mode="command" defaultMode="command" onChange={onChange} onSetDefault={vi.fn()} />);
    const select = screen.getByRole("combobox", { name: "Workspace" }) as HTMLSelectElement;
    const options = [...select.options];
    expect(options.map((option) => option.textContent)).toEqual([
      "Command Center",
      "Modern IDE",
      "Analytics",
      "Minimalist Zen",
      "Timeline"
    ]);
    expect(options.map((option) => option.disabled)).toEqual([false, false, false, false, false]);
    fireEvent.change(select, { target: { value: "ide" } });
    expect(onChange).toHaveBeenCalledWith("ide");
    onChange.mockClear();
    fireEvent.change(select, { target: { value: "zen" } });
    expect(onChange).toHaveBeenCalledWith("zen");
    onChange.mockClear();
    fireEvent.change(select, { target: { value: "timeline" } });
    expect(onChange).toHaveBeenCalledWith("timeline");
    onChange.mockClear();
    fireEvent.change(select, { target: { value: "analytics" } });
    expect(onChange).toHaveBeenCalledWith("analytics");
  });

  it("offers a separate default preference for the current live workspace", () => {
    const onSetDefault = vi.fn();
    render(<WorkspaceModes mode="ide" defaultMode="command" onChange={vi.fn()} onSetDefault={onSetDefault} />);
    fireEvent.click(screen.getByRole("button", { name: "Make Modern IDE the default workspace" }));
    expect(onSetDefault).toHaveBeenCalledWith("ide");
  });

  it("announces a failed preference save without claiming this is the default", () => {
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
    expect(screen.getByRole("button", { name: "Make Modern IDE the default workspace" })).toBeTruthy();
  });
});
