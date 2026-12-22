// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { TopBar } from "./TopBar";

afterEach(() => cleanup());

describe("TopBar", () => {
  it("names the current project once as the page heading", () => {
    render(<TopBar panel={null} onToggle={() => {}} projectName="Dream Command" />);
    const crumb = screen.getByRole("navigation", { name: "Breadcrumb" });
    expect(within(crumb).getByRole("heading", { level: 1 }).textContent).toBe("Dream Command");
    expect(crumb.querySelector("[aria-current='page']")?.textContent).toBe("Dream Command");
  });

  it("keeps primary destinations as labeled, hoverable icon buttons", () => {
    const { rerender } = render(<TopBar panel={null} onToggle={() => {}} />);
    const tools = screen.getByRole("navigation", { name: "Workspace tools" });
    const names = ["Files", "Sessions", "Agents", "Connections", "Tasks"];
    for (const name of names) {
      const button = within(tools).getByRole("button", { name });
      expect(button.textContent).toBe("");
      expect(button.title.length).toBeGreaterThan(0);
      expect(button.getAttribute("aria-pressed")).toBe("false");
    }
    rerender(<TopBar panel="agents" onToggle={() => {}} />);
    expect(within(tools).getByRole("button", { name: "Agents" }).getAttribute("aria-pressed")).toBe("true");
  });

  it("puts Audit and Studio adapters in More and closes it on selection or Escape", () => {
    const onToggle = vi.fn();
    render(<TopBar panel={null} onToggle={onToggle} />);
    expect(screen.queryByRole("button", { name: "Studio adapters" })).toBeNull();
    const more = screen.getByRole("button", { name: "More sections" });
    fireEvent.click(more);
    expect(more.getAttribute("aria-expanded")).toBe("true");
    fireEvent.click(screen.getByRole("button", { name: "Studio adapters" }));
    expect(onToggle).toHaveBeenCalledWith("connectors");
    expect(more.getAttribute("aria-expanded")).toBe("false");
    fireEvent.click(more);
    fireEvent.keyDown(screen.getByRole("group", { name: "More sections" }), { key: "Escape" });
    expect(more.getAttribute("aria-expanded")).toBe("false");
    fireEvent.click(more);
    fireEvent.click(screen.getByRole("button", { name: "Audit log" }));
    expect(onToggle).toHaveBeenLastCalledWith("audit");
  });

  it("routes primary actions and keeps the theme control accessible", () => {
    const onToggle = vi.fn();
    const onThemeChange = vi.fn();
    render(<TopBar panel="files" onToggle={onToggle} theme="dark" onThemeChange={onThemeChange} />);
    fireEvent.click(screen.getByRole("button", { name: "Files" }));
    fireEvent.click(screen.getByRole("button", { name: "Tasks" }));
    fireEvent.click(screen.getByRole("button", { name: "Use light theme" }));
    expect(onToggle.mock.calls).toEqual([["files"], ["tasks"]]);
    expect(onThemeChange).toHaveBeenCalledOnce();
  });
});
