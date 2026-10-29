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

  it("has a Files and a Connectors button, each pressed only while its panel is open", () => {
    const { rerender } = render(<TopBar panel={null} onToggle={() => {}} />);
    const pressed = (name: RegExp) => screen.getByRole("button", { name }).getAttribute("aria-pressed");
    expect(pressed(/^files$/i)).toBe("false");
    expect(pressed(/^connectors$/i)).toBe("false");
    rerender(<TopBar panel="files" onToggle={() => {}} />);
    expect(pressed(/^files$/i)).toBe("true");
    expect(pressed(/^connectors$/i)).toBe("false");
    rerender(<TopBar panel="connectors" onToggle={() => {}} />);
    expect(pressed(/^files$/i)).toBe("false");
    expect(pressed(/^connectors$/i)).toBe("true");
  });

  it("asks for the panel whose button was pressed, whether or not it is already open", () => {
    const onToggle = vi.fn();
    render(<TopBar panel="files" onToggle={onToggle} />);
    fireEvent.click(screen.getByRole("button", { name: /^files$/i }));
    fireEvent.click(screen.getByRole("button", { name: /^connectors$/i }));
    expect(onToggle.mock.calls).toEqual([["files"], ["connectors"]]);
  });
});
