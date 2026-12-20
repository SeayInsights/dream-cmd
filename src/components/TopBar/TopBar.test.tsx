// @vitest-environment jsdom
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { TopBar } from "./TopBar";

afterEach(() => cleanup());

describe("TopBar", () => {
  it("names where the owner is: Main, as the current place", () => {
    render(<TopBar panel={null} onToggle={() => {}} />);
    const crumb = screen.getByRole("navigation", { name: /breadcrumb/i });
    expect(crumb.textContent).toBe("Main");
    expect(crumb.querySelector("[aria-current='page']")?.textContent).toBe("Main");
  });

  it("has a Files, a Sessions, a Tasks, an Audit and a Connectors button, each pressed only while its panel is open", () => {
    const { rerender } = render(<TopBar panel={null} onToggle={() => {}} />);
    const pressed = (name: RegExp) => screen.getByRole("button", { name }).getAttribute("aria-pressed");
    const all = () => [pressed(/^files$/i), pressed(/^sessions$/i), pressed(/^tasks$/i), pressed(/^audit$/i), pressed(/^connectors$/i)];
    expect(all()).toEqual(["false", "false", "false", "false", "false"]);
    rerender(<TopBar panel="files" onToggle={() => {}} />);
    expect(all()).toEqual(["true", "false", "false", "false", "false"]);
    rerender(<TopBar panel="sessions" onToggle={() => {}} />);
    expect(all()).toEqual(["false", "true", "false", "false", "false"]);
    rerender(<TopBar panel="tasks" onToggle={() => {}} />);
    expect(all()).toEqual(["false", "false", "true", "false", "false"]);
    rerender(<TopBar panel="audit" onToggle={() => {}} />);
    expect(all()).toEqual(["false", "false", "false", "true", "false"]);
    rerender(<TopBar panel="connectors" onToggle={() => {}} />);
    expect(all()).toEqual(["false", "false", "false", "false", "true"]);
  });

  it("lists its buttons in the order Files, Sessions, Agents, Connections, Tasks, Audit, Connectors", () => {
    render(<TopBar panel={null} onToggle={() => {}} />);
    expect(screen.getAllByRole("button").map((b) => b.textContent)).toEqual(["Files", "Sessions", "Agents", "Connections", "Tasks", "Audit", "Connectors"]);
  });

  it("asks for the panel whose button was pressed, whether or not it is already open", () => {
    const onToggle = vi.fn();
    render(<TopBar panel="files" onToggle={onToggle} />);
    fireEvent.click(screen.getByRole("button", { name: /^files$/i }));
    fireEvent.click(screen.getByRole("button", { name: /^connectors$/i }));
    fireEvent.click(screen.getByRole("button", { name: /^tasks$/i }));
    fireEvent.click(screen.getByRole("button", { name: /^audit$/i }));
    fireEvent.click(screen.getByRole("button", { name: /^sessions$/i }));
    expect(onToggle.mock.calls).toEqual([["files"], ["connectors"], ["tasks"], ["audit"], ["sessions"]]);
  });
});
