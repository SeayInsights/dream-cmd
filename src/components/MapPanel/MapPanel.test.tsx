// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { MapPanel, countAuthors, orderBranches } from "./MapPanel";
import type { MapClient, MapImports } from "./mapClient";

afterEach(() => cleanup());

const settle = () => act(async () => void (await new Promise<void>((resolve) => setTimeout(resolve, 0))));

export const IMPORTS: MapImports = {
  layers: [{ name: "app", files: 2, rank: 0 }, { name: "ui", files: 3, rank: 1 }, { name: "lib", files: 5, rank: 2 }],
  links: [
    { from: "app", to: "ui", pairs: 2, examples: [{ from: "app/main.ts", line: 12, to: "ui/index.tsx" }, { from: "app/other.ts", line: 3, to: "ui/button.tsx" }] },
    { from: "app", to: "lib", pairs: 1, examples: [{ from: "app/main.ts", line: 4, to: "lib/core.ts" }] },
    { from: "lib", to: "app", pairs: 1, examples: [{ from: "lib/hooks.ts", line: 9, to: "app/state.ts" }] }
  ],
  files: [
    { path: "lib/core.ts", layer: "lib", imports: 0, importedBy: 4 },
    { path: "lib/hooks.ts", layer: "lib", imports: 1, importedBy: 1 },
    { path: "app/main.ts", layer: "app", imports: 3, importedBy: 0 }
  ],
  parsed: 10,
  skipped: 0,
  truncated: false,
  notices: []
};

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
  imports: async () => IMPORTS,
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

describe("the import diagram", () => {
  const open = async (onOpenFile = vi.fn()) => {
    render(<MapPanel repo="C:/work/repo" client={client()} onOpenFile={onOpenFile} />);
    await settle();
    fireEvent.click(screen.getByRole("tab", { name: "Imports" }));
    await settle();
    return onOpenFile;
  };

  it("draws a box per folder and an arrow per link, and hovering an arrow shows the file and line behind it", async () => {
    await open();
    expect(screen.getAllByRole("button").filter((el) => /files$/.test(el.getAttribute("aria-label") ?? "")).map((el) => el.getAttribute("aria-label"))).toEqual(["app, 2 files", "ui, 3 files", "lib, 5 files"]);
    const arrow = screen.getByRole("button", { name: /^app imports ui/ });
    fireEvent.mouseEnter(arrow);
    expect(within(screen.getByRole("list", { name: "Imports behind this arrow" })).getAllByRole("button").map((b) => b.textContent)).toEqual(["app/main.ts:12 → ui/index.tsx", "app/other.ts:3 → ui/button.tsx"]);
    // an arrow that runs back up is drawn dashed
    expect(screen.getByRole("button", { name: /^lib imports app/ }).getAttribute("class")).toContain("map-back");
  });

  it("lists a box's files, opens one, and keeps what was clicked when the pointer leaves", async () => {
    const onOpenFile = await open();
    const box = screen.getByRole("button", { name: "lib, 5 files" });
    fireEvent.click(box);
    fireEvent.mouseLeave(box);
    const files = within(screen.getByRole("list", { name: "Files in this folder" }));
    expect(files.getAllByRole("button").map((b) => b.textContent)).toEqual(["lib/core.ts", "lib/hooks.ts"]);
    fireEvent.click(files.getByRole("button", { name: "lib/hooks.ts" }));
    expect(onOpenFile).toHaveBeenCalledWith("lib/hooks.ts");
  });

  it("reads the imports only when the diagram is asked for", async () => {
    const imports = vi.fn(async () => IMPORTS);
    render(<MapPanel repo="C:/work/repo" client={client({ imports })} />);
    await settle();
    expect(imports).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("tab", { name: "Imports" }));
    await settle();
    expect(imports).toHaveBeenCalledTimes(1);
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
