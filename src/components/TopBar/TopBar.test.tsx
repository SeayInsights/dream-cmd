// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { TopBar } from "./TopBar";
import { openAccount } from "../AccountDialog/openAccount";

afterEach(() => cleanup());

describe("TopBar", () => {
  it("shows_the_workspace_modes_in_the_header", () => {
    const onModeChange = vi.fn();
    render(<TopBar panel={null} onToggle={() => {}} mode="analytics" onModeChange={onModeChange} />);
    const header = document.querySelector(".top-bar") as HTMLElement;
    expect(within(header).getByRole("heading", { level: 1, name: "Analytics" })).toBeTruthy();
    expect(within(header).getByRole("group", { name: "Workspace modes" }).querySelectorAll("button")).toHaveLength(6);
    expect(header.querySelector(".tb-title")?.textContent).toBe("Analytics");
    fireEvent.click(within(header).getByRole("button", { name: "Open Timeline workspace" }));
    expect(within(header).queryByRole("button", { name: /default workspace/i })).toBeNull();
    expect(onModeChange).toHaveBeenCalledWith("timeline");
  });

  it("adds and closes workspace tabs", () => {
    const onModeChange = vi.fn();
    const onCloseTab = vi.fn();
    render(<TopBar panel={null} onToggle={() => {}} mode="analytics" onModeChange={onModeChange} openTabs={["command", "analytics"]} onCloseTab={onCloseTab} />);
    expect(screen.getByRole("tab", { name: "Analytics" }).getAttribute("aria-selected")).toBe("true");
    fireEvent.click(screen.getByRole("button", { name: "Add tab" }));
    fireEvent.click(screen.getByRole("menuitem", { name: "Board" }));
    fireEvent.click(screen.getByRole("button", { name: "Close Analytics tab" }));
    expect(onModeChange).toHaveBeenCalledWith("board");
    expect(onCloseTab).toHaveBeenCalledWith("analytics");
  });

  it("puts Agents, Connections and Gate in the three-dots menu when the window is too narrow for them", () => {
    const real = window.matchMedia;
    window.matchMedia = ((query: string) => ({ matches: true, media: query, addEventListener: () => {}, removeEventListener: () => {} })) as unknown as typeof window.matchMedia;
    try {
      const onToggle = vi.fn();
      render(<TopBar panel={null} onToggle={onToggle} />);
      const tools = screen.getByRole("navigation", { name: "Workspace tools" });
      // not on the bar, where they would overlap their neighbours
      expect(within(tools).queryByRole("button", { name: "Agents" })).toBeNull();
      expect(within(tools).queryByRole("button", { name: "Approval gate" })).toBeNull();
      fireEvent.click(screen.getByRole("button", { name: "More tools" }));
      for (const name of ["Agents", "Connections", "Approval gate", "Templates", "Audit log"]) expect(screen.getByRole("button", { name })).toBeTruthy();
      fireEvent.click(screen.getByRole("button", { name: "Approval gate" }));
      expect(onToggle).toHaveBeenCalledWith("gate");
    } finally {
      window.matchMedia = real;
    }
  });

  it("keeps the Add tab button outside the strip that scrolls, so a full strip cannot scroll it out of sight", () => {
    render(<TopBar panel={null} onToggle={() => {}} mode="analytics" onModeChange={() => {}} openTabs={["command", "ide", "zen", "timeline", "board", "analytics"]} />);
    expect(screen.getByRole("tablist", { name: "Open tabs" }).contains(screen.getByRole("button", { name: "Add tab" }))).toBe(false);
  });

  it("shows the name beside each daily tool and puts the others in a More menu", () => {
    const onToggle = vi.fn();
    render(<TopBar panel={null} onToggle={onToggle} onOpenSetup={() => {}} />);
    const tools = screen.getByRole("navigation", { name: "Workspace tools" });
    // the daily tools say what they are, in words, and still say it to a screen reader
    expect(within(tools).getByRole("button", { name: "Agents" }).textContent).toBe("Agents");
    expect(within(tools).getByRole("button", { name: "Connections" }).textContent).toBe("Connections");
    expect(within(tools).getByRole("button", { name: "Approval gate" }).textContent).toBe("Gate");
    // the rest are not on the bar until More is opened
    expect(screen.queryByRole("button", { name: "Templates" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Audit log" })).toBeNull();
    const more = screen.getByRole("button", { name: "More tools" });
    expect(more.getAttribute("aria-expanded")).toBe("false");
    fireEvent.click(more);
    expect(more.getAttribute("aria-expanded")).toBe("true");
    const list = screen.getByRole("group", { name: "More tools" });
    expect(within(list).getAllByRole("button").map((button) => button.textContent)).toEqual(["Templates", "Audit log", "Setup guide"]);
    // Escape closes it and gives the focus back to the button that opened it
    fireEvent.keyDown(list, { key: "Escape" });
    expect(screen.queryByRole("group", { name: "More tools" })).toBeNull();
    expect(document.activeElement).toBe(more);
    // choosing one does it, and closes the menu
    fireEvent.click(more);
    fireEvent.click(screen.getByRole("button", { name: "Audit log" }));
    expect(onToggle).toHaveBeenCalledWith("audit");
    expect(screen.queryByRole("group", { name: "More tools" })).toBeNull();
  });

  it("keeps primary destinations as labeled, hoverable buttons", () => {
    const { rerender } = render(<TopBar panel={null} onToggle={() => {}} />);
    const tools = screen.getByRole("navigation", { name: "Workspace tools" });
    const names = ["Agents", "Connections", "Approval gate", "Files", "Sessions", "Tasks"];
    for (const name of names) {
      const button = within(tools).getByRole("button", { name });
      expect(button.title.length).toBeGreaterThan(0);
      expect(button.getAttribute("aria-pressed")).toBe("false");
    }
    rerender(<TopBar panel="agents" onToggle={() => {}} />);
    expect(within(tools).getByRole("button", { name: "Agents" }).getAttribute("aria-pressed")).toBe("true");
  });

  it("reports Connections selected only when its panel is active", () => {
    const { rerender } = render(<TopBar panel="connections" onToggle={() => {}} mode="command" />);
    const connections = screen.getByRole("button", { name: "Connections" });
    expect(connections.getAttribute("aria-pressed")).toBe("true");
    rerender(<TopBar panel="agents" onToggle={() => {}} mode="command" />);
    expect(connections.getAttribute("aria-pressed")).toBe("false");
    expect(screen.getByRole("button", { name: "Agents" }).getAttribute("aria-pressed")).toBe("true");
  });

  it("opens Audit directly and leaves the agent and tool controls available", () => {
    const onToggle = vi.fn();
    render(<TopBar panel={null} onToggle={onToggle} />);
    fireEvent.click(screen.getByRole("button", { name: "More tools" }));
    fireEvent.click(screen.getByRole("button", { name: "Audit log" }));
    expect(onToggle).toHaveBeenCalledWith("audit");
    expect(screen.queryByRole("button", { name: "Studio adapters" })).toBeNull();
    expect(screen.queryByRole("button", { name: "More sections" })).toBeNull();
    expect(screen.getByRole("button", { name: "Agents" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Connections" })).toBeTruthy();
  });

  it("lists the sessions that wait for the owner and opens the one chosen", () => {
    const open = vi.fn();
    render(<TopBar panel={null} onToggle={() => {}} liveSessionCount={1} needsYou={[{ id: "s1", label: "claude in app" }, { id: "s2", label: "codex in api" }]} onOpenSession={open} />);
    expect(screen.getByLabelText("1 live local sessions").textContent).toBe("1 live");
    fireEvent.click(screen.getByLabelText("2 waiting for you"));
    fireEvent.click(within(screen.getByRole("list", { name: "Sessions waiting for you" })).getByRole("button", { name: "codex in api" }));
    expect(open).toHaveBeenCalledWith("s2");
  });

  it("shows live local session count when provided", () => {
    render(<TopBar panel={null} onToggle={() => {}} liveSessionCount={3} />);
    expect(screen.getByLabelText("3 live local sessions").textContent).toBe("3 live");
  });

  it("routes primary actions and keeps the theme control accessible", () => {
    const onToggle = vi.fn();
    const onThemeChange = vi.fn();
    render(<TopBar panel="files" onToggle={onToggle} theme="dark" onThemeChange={onThemeChange} />);
    fireEvent.click(screen.getByRole("button", { name: "Agents" }));
    fireEvent.click(screen.getByRole("button", { name: "Connections" }));
    fireEvent.click(screen.getByRole("button", { name: "Use light theme" }));
    expect(onToggle.mock.calls).toEqual([["agents"], ["connections"]]);
    expect(onThemeChange).toHaveBeenCalledOnce();
  });

  it("puts add and remove project folder under one Project actions menu, with words", () => {
    const projects = [{ id: "a", name: "Alpha" }, { id: "b", name: "Beta" }] as never;
    render(<TopBar panel={null} onToggle={() => {}} projects={projects} selectedProjectId="a" onSelectProject={() => {}} onAddProject={async () => {}} onRemoveProject={async () => {}} />);
    expect(screen.queryByRole("button", { name: "Add project" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Remove project" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Project actions" }));
    const menu = screen.getByRole("menu", { name: "Project actions" });
    expect(within(menu).getByRole("menuitem", { name: "Add a project folder…" })).toBeTruthy();
    fireEvent.click(within(menu).getByRole("menuitem", { name: "Remove Alpha from this menu…" }));
    expect(screen.queryByRole("menu", { name: "Project actions" })).toBeNull();
    expect(screen.getByRole("dialog", { name: "Remove Alpha" })).toBeTruthy();
  });

  it("opens the profile dialog, the one place that signs in, when another panel asks for a sign-in", () => {
    render(<TopBar panel={null} onToggle={() => {}} />);
    expect(screen.queryByRole("dialog")).toBeNull();
    act(() => { openAccount(); });
    expect(screen.getByRole("dialog")).toBeTruthy();
    expect(screen.getByRole("tab", { name: "Sign-in" }).getAttribute("aria-selected"), "it opens on the Sign-in page").toBe("true");
  });
});
