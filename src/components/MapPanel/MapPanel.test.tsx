// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { MapPanel, countAuthors, orderBranches } from "./MapPanel";
import type { MapClient } from "./mapClient";

afterEach(() => cleanup());

const settle = () => act(async () => void (await new Promise<void>((resolve) => setTimeout(resolve, 0))));

const client = (over: Partial<MapClient> = {}): MapClient => ({
  files: async () => ({
    total: 1234,
    layers: [{ name: "src", files: 1000, inside: [{ name: "components", files: 700 }, { name: "shell", files: 30 }] }, { name: "", files: 4, inside: [] }],
    types: [{ name: "ts", files: 600 }, { name: "rs", files: 90 }],
    truncated: false,
    notices: []
  }),
  authors: async () => ["Ada", "Lin", "Ada", "Ada", "Lin", "Grace"],
  branches: async () => ({ names: ["main", "feat/map", "old"], current: "feat/map", inWorktree: ["main"], truncated: false }),
  changed: async () => ({ files: ["src/a.ts", "README.md"], total: 2 }),
  ...over
});

describe("MapPanel", () => {
  it("shows the folder's files, branches, contributors and changed files, counted and read with no model", async () => {
    const open = vi.fn();
    const changes = vi.fn();
    render(<MapPanel repo="C:/work/repo" client={client()} onOpenFile={open} onOpenChanges={changes} />);
    await settle();
    expect(screen.getByText("Map of repo")).toBeTruthy();
    const folders = within(screen.getByRole("list", { name: "Folders" }));
    expect(folders.getByText("src")).toBeTruthy();
    expect(folders.getByText("components 700 · shell 30")).toBeTruthy();
    expect(folders.getByText("top level")).toBeTruthy();
    expect(within(screen.getByRole("list", { name: "File types" })).getByText("ts")).toBeTruthy();
    const branches = within(screen.getByRole("list", { name: "Branches" }));
    expect(branches.getByText("this folder").previousSibling?.textContent).toBe("feat/map");
    expect(branches.getByText("worktree").previousSibling?.textContent).toBe("main");
    // contributors are counted from the commits, most first
    expect(within(screen.getByRole("list", { name: "Contributors" })).getAllByRole("listitem").map((li) => li.textContent)).toEqual(["Ada3", "Lin2", "Grace1"]);
    fireEvent.click(screen.getByRole("button", { name: "src/a.ts" }));
    expect(open).toHaveBeenCalledWith("src/a.ts");
    fireEvent.click(screen.getByRole("button", { name: "Open Changes" }));
    expect(changes).toHaveBeenCalled();
  });

  it("keeps every part that could be read when one cannot", async () => {
    render(<MapPanel repo="C:/work/repo" client={client({ branches: async () => { throw new Error("git is not installed"); } })} />);
    await settle();
    expect(within(screen.getByRole("region", { name: "Branches" })).getByRole("alert").textContent).toBe("git is not installed");
    expect(screen.getByRole("list", { name: "Folders" })).toBeTruthy();
    expect(screen.getByRole("list", { name: "Contributors" })).toBeTruthy();
  });

  it("reads again for another folder and on Refresh", async () => {
    const files = vi.fn(client().files);
    const view = render(<MapPanel repo="C:/a" client={client({ files })} />);
    await settle();
    fireEvent.click(screen.getByRole("button", { name: "Refresh" }));
    await settle();
    expect(files).toHaveBeenCalledTimes(2);
    view.rerender(<MapPanel repo="C:/b" client={client({ files })} />);
    await settle();
    expect(files).toHaveBeenLastCalledWith("C:/b");
  });
});

describe("orderBranches", () => {
  it("puts this folder's branch first, then worktree branches, so they are never cut from a long list", () => {
    expect(orderBranches({ names: ["a", "b", "main", "c", "wip"], current: "main", inWorktree: ["wip", "main"], truncated: false })).toEqual(["main", "wip", "a", "b", "c"]);
  });
});

describe("countAuthors", () => {
  it("counts by name, most commits first, and a tie by name", () => {
    expect(countAuthors(["b", "a", "b", "a", "c"])).toEqual([{ name: "a", commits: 2 }, { name: "b", commits: 2 }, { name: "c", commits: 1 }]);
  });
});
