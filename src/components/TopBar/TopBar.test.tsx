// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { TopBar } from "./TopBar";
import { openAccount } from "../AccountDialog/openAccount";

afterEach(() => cleanup());

describe("TopBar", () => {
  it("has only Messages, Plan and Insights as pages, with no menus, no mode rail and no tab strip", () => {
    render(<TopBar place="messages" onGo={() => {}} onOpenSetup={() => {}} />);
    const pages = screen.getByRole("navigation", { name: "Pages" });
    expect(within(pages).getAllByRole("button").map((button) => button.textContent)).toEqual(["Messages", "Plan", "Insights"]);
    expect(within(pages).getByRole("button", { name: /Messages/ }).getAttribute("aria-pressed")).toBe("true");
    expect(within(pages).queryByRole("button", { name: /Overview|Gate|Agents/ })).toBeNull();
    expect(screen.queryByRole("menu")).toBeNull();
    expect(screen.queryByRole("tablist")).toBeNull();
    expect(screen.queryByRole("group", { name: "Workspace modes" })).toBeNull();
  });

  it("opens each page when pressed and marks the page that is open", () => {
    const onGo = vi.fn();
    const { rerender } = render(<TopBar place="messages" onGo={onGo} />);
    for (const name of ["Plan", "Insights", "Messages"]) fireEvent.click(screen.getByRole("button", { name }));
    expect(onGo.mock.calls.map(([place]) => place)).toEqual(["plan", "insights", "messages"]);
    rerender(<TopBar place="plan" onGo={onGo} />);
    expect(screen.getByRole("button", { name: "Plan" }).getAttribute("aria-pressed")).toBe("true");
    expect(screen.getByRole("button", { name: "Messages" }).getAttribute("aria-pressed")).toBe("false");
  });

  it("closes the project actions and the sessions waiting for you when the owner presses elsewhere", () => {
    const projects = [{ id: "a", name: "Alpha" }, { id: "b", name: "Beta" }] as never;
    render(<TopBar projects={projects} selectedProjectId="a" onSelectProject={() => {}} onRemoveProject={() => {}} liveSessionCount={1} needsYou={[{ id: "s1", label: "claude in app" }]} />);
    fireEvent.click(screen.getByRole("button", { name: "Project actions" }));
    expect(screen.getByRole("menu", { name: "Project actions" })).toBeTruthy();
    fireEvent.pointerDown(document.body);
    expect(screen.queryByRole("menu", { name: "Project actions" })).toBeNull();
    const waiting = document.querySelector(".tb-needs-you") as HTMLDetailsElement;
    waiting.open = true;
    fireEvent.pointerDown(document.body);
    expect(waiting.open).toBe(false);
  });

  it("lists the sessions that wait for the owner and opens the one chosen", () => {
    const open = vi.fn();
    render(<TopBar liveSessionCount={1} needsYou={[{ id: "s1", label: "claude in app" }, { id: "s2", label: "codex in api" }]} onOpenSession={open} />);
    expect(screen.getByLabelText("1 live local sessions").textContent).toBe("1 live");
    fireEvent.click(screen.getByLabelText("2 waiting for you"));
    fireEvent.click(within(screen.getByRole("list", { name: "Sessions waiting for you" })).getByRole("button", { name: "codex in api" }));
    expect(open).toHaveBeenCalledWith("s2");
  });

  it("shows live local session count when provided", () => {
    render(<TopBar liveSessionCount={3} />);
    expect(screen.getByLabelText("3 live local sessions").textContent).toBe("3 live");
  });

  it("keeps the theme control in the bar and accessible", () => {
    const onThemeChange = vi.fn();
    render(<TopBar theme="dark" onThemeChange={onThemeChange} />);
    fireEvent.click(screen.getByRole("button", { name: "Use light theme" }));
    expect(onThemeChange).toHaveBeenCalledOnce();
    expect(document.querySelector(".top-bar")?.contains(screen.getByRole("button", { name: "Use light theme" }))).toBe(true);
  });

  it("puts add and remove project folder under one Project actions menu, with words", () => {
    const projects = [{ id: "a", name: "Alpha" }, { id: "b", name: "Beta" }] as never;
    render(<TopBar projects={projects} selectedProjectId="a" onSelectProject={() => {}} onAddProject={async () => {}} onRemoveProject={async () => {}} />);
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
    render(<TopBar />);
    expect(screen.queryByRole("dialog")).toBeNull();
    act(() => { openAccount(); });
    expect(screen.getByRole("dialog")).toBeTruthy();
    expect(screen.getByRole("tab", { name: "Sign-in" }).getAttribute("aria-selected"), "it opens on the Sign-in page").toBe("true");
  });
});
