// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { WorkspaceModes } from "./WorkspaceModes";

afterEach(cleanup);

describe("WorkspaceModes", () => {
  it("names all five workspaces and makes unfinished views unavailable", () => {
    const onChange = vi.fn();
    render(<WorkspaceModes mode="command" defaultMode="command" onChange={onChange} onSetDefault={vi.fn()} />);
    const select = screen.getByRole("combobox", { name: "Workspace" }) as HTMLSelectElement;
    const options = [...select.options];
    expect(options.map((option) => option.textContent)).toEqual([
      "Command Center",
      "Modern IDE",
      "Analytics · In development",
      "Minimalist Zen · In development",
      "Timeline · In development"
    ]);
    expect(options.map((option) => option.disabled)).toEqual([false, false, true, true, true]);
    fireEvent.change(select, { target: { value: "ide" } });
    expect(onChange).toHaveBeenCalledWith("ide");
  });

  it("offers a separate default preference for the current live workspace", () => {
    const onSetDefault = vi.fn();
    render(<WorkspaceModes mode="ide" defaultMode="command" onChange={vi.fn()} onSetDefault={onSetDefault} />);
    fireEvent.click(screen.getByRole("button", { name: "Make Modern IDE the default workspace" }));
    expect(onSetDefault).toHaveBeenCalledWith("ide");
  });
});
