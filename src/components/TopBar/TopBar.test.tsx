// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { TopBar } from "./TopBar";
import { openAccount } from "../AccountDialog/openAccount";

afterEach(() => cleanup());

describe("TopBar", () => {
  it("has only Overview, Messages, Plan and Insights as pages, with no menus, no mode rail and no tab strip", () => {
    render(<TopBar place="messages" onGo={() => {}} onOpenSetup={() => {}} />);
    const pages = screen.getByRole("navigation", { name: "Pages" });
    expect(within(pages).getAllByRole("button").map((button) => button.textContent)).toEqual(["Overview", "Messages", "Plan", "Insights"]);
    expect(within(pages).getByRole("button", { name: /Messages/ }).getAttribute("aria-pressed")).toBe("true");
    expect(within(pages).queryByRole("button", { name: /Gate|Agents/ })).toBeNull();
    expect(screen.queryByRole("menu")).toBeNull();
    expect(screen.queryByRole("tablist")).toBeNull();
    expect(screen.queryByRole("group", { name: "Workspace modes" })).toBeNull();
  });

  it("opens each page when pressed and marks the page that is open", () => {
    const onGo = vi.fn();
    const { rerender } = render(<TopBar place="messages" onGo={onGo} />);
    for (const name of ["Plan", "Insights", "Messages", "Overview"]) fireEvent.click(screen.getByRole("button", { name }));
    expect(onGo.mock.calls.map(([place]) => place)).toEqual(["plan", "insights", "messages", "overview"]);
    rerender(<TopBar place="plan" onGo={onGo} />);
    expect(screen.getByRole("button", { name: "Plan" }).getAttribute("aria-pressed")).toBe("true");
    expect(screen.getByRole("button", { name: "Messages" }).getAttribute("aria-pressed")).toBe("false");
  });

  it("closes the removal question and the sessions waiting for you when the owner presses elsewhere", () => {
    const projects = [{ id: "a", name: "Alpha" }, { id: "b", name: "Beta" }] as never;
    render(<TopBar projects={projects} selectedProjectId="a" onSelectProject={() => {}} onRemoveProject={() => {}} liveSessionCount={1} needsYou={[{ id: "s1", label: "claude in app" }]} />);
    fireEvent.change(screen.getByRole("combobox", { name: "Project" }), { target: { value: "__remove" } });
    expect(screen.getByRole("dialog", { name: "Remove Alpha" })).toBeTruthy();
    fireEvent.pointerDown(document.body);
    expect(screen.queryByRole("dialog", { name: "Remove Alpha" })).toBeNull();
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

  it("puts add, remove and hidden projects at the foot of the project dropdown, with words and no three-dots button", () => {
    const projects = [{ id: "a", name: "Alpha" }, { id: "b", name: "Beta" }] as never;
    const onSelect = vi.fn();
    const onRestore = vi.fn();
    render(<TopBar projects={projects} selectedProjectId="a" onSelectProject={onSelect} onAddProject={async () => {}} onRemoveProject={async () => {}} hiddenProjects={[{ id: "c", name: "Gamma" }]} onRestoreProject={onRestore} />);
    expect(screen.queryByRole("button", { name: "Project actions" })).toBeNull();
    const select = screen.getByRole("combobox", { name: "Project" }) as HTMLSelectElement;
    expect([...select.options].map((option) => option.textContent)).toEqual(["Alpha", "Beta", "Add a project folder…", "Remove Alpha from this menu…", "Hidden projects (1)…"]);
    fireEvent.change(select, { target: { value: "b" } });
    expect(onSelect).toHaveBeenCalledWith("b");
    fireEvent.change(select, { target: { value: "__add" } });
    expect(screen.getByRole("form", { name: "New project" })).toBeTruthy();
    fireEvent.change(select, { target: { value: "__remove" } });
    expect(screen.getByRole("dialog", { name: "Remove Alpha" })).toBeTruthy();
    fireEvent.change(select, { target: { value: "__hidden" } });
    fireEvent.click(within(screen.getByRole("group", { name: "Hidden projects" })).getByRole("button", { name: "Restore Gamma" }));
    expect(onRestore).toHaveBeenCalledWith("c");
    expect(onSelect).toHaveBeenCalledTimes(1);
  });

  it("opens the profile dialog, the one place that signs in, when another panel asks for a sign-in", () => {
    render(<TopBar />);
    expect(screen.queryByRole("dialog")).toBeNull();
    act(() => { openAccount(); });
    expect(screen.getByRole("dialog")).toBeTruthy();
    expect(screen.getByRole("tab", { name: "Sign-in" }).getAttribute("aria-selected"), "it opens on the Sign-in page").toBe("true");
  });
});
