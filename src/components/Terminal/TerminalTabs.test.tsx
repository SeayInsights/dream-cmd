// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeAll, describe, expect, it } from "vitest";
import { FakePtyClient } from "./fakePty";
import { TerminalTabs } from "./TerminalTabs";

// the same page facts xterm asks of jsdom as in Terminal.test.tsx
beforeAll(() => {
  window.matchMedia ??= ((query: string) => ({ matches: false, media: query, onchange: null, addEventListener: () => {}, removeEventListener: () => {}, addListener: () => {}, removeListener: () => {}, dispatchEvent: () => false })) as unknown as typeof window.matchMedia;
  globalThis.ResizeObserver ??= class { observe() {} unobserve() {} disconnect() {} } as unknown as typeof ResizeObserver;
});
afterEach(() => cleanup());
const settle = () => act(async () => void (await new Promise<void>((resolve) => setTimeout(resolve, 0))));

describe("Terminal tabs", () => {
  it("starts one shell, adds another per tab in the same folder, and keeps both running while one is in front", async () => {
    const client = new FakePtyClient();
    render(<TerminalTabs client={client} cwd="C:/work" />);
    await settle();
    expect(client.spawns).toHaveLength(1);
    fireEvent.click(screen.getByRole("button", { name: "New terminal" }));
    await settle();
    expect(client.spawns.map((s) => s.options.cwd)).toEqual(["C:/work", "C:/work"]);
    expect(screen.getAllByRole("tab").map((t) => t.getAttribute("aria-selected"))).toEqual(["false", "true"]);
    fireEvent.click(screen.getByRole("tab", { name: "Terminal 1" }));
    expect(client.handles.map((h) => h.kills), "choosing a tab ends no shell").toEqual([0, 0]);
  });

  it("ends only the shell of the tab that is closed", async () => {
    const client = new FakePtyClient();
    let emptied = 0;
    render(<TerminalTabs client={client} cwd="C:/work" onEmpty={() => { emptied += 1; }} />);
    await settle();
    fireEvent.click(screen.getByRole("button", { name: "New terminal" }));
    await settle();
    fireEvent.click(screen.getByRole("button", { name: "Close Terminal 2" }));
    await settle();
    expect(client.handles.map((h) => h.kills)).toEqual([0, 1]);
    expect(screen.getAllByRole("tab")).toHaveLength(1);
    fireEvent.click(screen.getByRole("button", { name: "Close Terminal 1" }));
    await settle();
    expect(screen.getByText(/No terminal is open/)).toBeTruthy();
    expect(emptied, "the panel is told once, when the last shell is gone, and not before").toBe(1);
  });
});
