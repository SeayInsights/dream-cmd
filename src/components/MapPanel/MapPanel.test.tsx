// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { MapPanel, countAuthors, orderBranches } from "./MapPanel";
import { IMPORTS } from "./fakeMap";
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
  imports: async () => IMPORTS,
  save: async () => undefined,
  savePng: async () => null,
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

describe("exporting the map", () => {
  it("saves the map as Markdown and JSON in the project, counted from the files, and says where", async () => {
    const save = vi.fn(async (_root: string, _path: string, _text: string) => undefined);
    render(<MapPanel repo="C:/work/repo" client={client({ save })} />);
    await settle();
    fireEvent.click(screen.getByRole("button", { name: "Save map for agents" }));
    await settle();
    expect(save.mock.calls.map((call) => call[1])).toEqual([".dream-command/map.md", ".dream-command/map.json"]);
    expect(save.mock.calls[0][0]).toBe("C:/work/repo");
    expect(String(save.mock.calls[0][2])).toContain("## Folders");
    expect(screen.getByRole("status").textContent).toContain(".dream-command/map.md and .dream-command/map.json");
  });

  it("copies the diagram as Mermaid source", async () => {
    const writeText = vi.fn(async (_text: string) => undefined);
    Object.assign(navigator, { clipboard: { writeText } });
    render(<MapPanel repo="C:/work/repo" client={client()} />);
    await settle();
    fireEvent.click(screen.getByRole("tab", { name: "Imports" }));
    await settle();
    fireEvent.click(screen.getByRole("button", { name: "Copy Mermaid" }));
    await settle();
    expect(String(writeText.mock.calls[0][0]).startsWith("flowchart TD")).toBe(true);
  });

  it("shows the Mermaid source to copy by hand when the clipboard cannot be written, and does not leave the panel waiting", async () => {
    Object.assign(navigator, { clipboard: { writeText: () => Promise.reject(new Error("blocked")) } });
    render(<MapPanel repo="C:/work/repo" client={client()} />);
    await settle();
    fireEvent.click(screen.getByRole("tab", { name: "Imports" }));
    await settle();
    fireEvent.click(screen.getByRole("button", { name: "Copy Mermaid" }));
    await settle();
    expect((screen.getByLabelText("Mermaid source") as HTMLTextAreaElement).value.startsWith("flowchart TD")).toBe(true);
    expect((screen.getByRole("button", { name: "Save map for agents" }) as HTMLButtonElement).disabled).toBe(false);
  });

  it("asks an agent only after the owner has seen what is sent and said send, and saves the answer next to the map", async () => {
    const summarize = vi.fn(async (_root: string, _prompt: string) => "A short summary.");
    const save = vi.fn(async (_root: string, _path: string, _text: string) => undefined);
    render(<MapPanel repo="C:/work/repo" client={client({ summarize, save })} />);
    await settle();
    fireEvent.click(screen.getByRole("button", { name: "Summarize this folder" }));
    await settle();
    expect(summarize, "nothing is sent by the first press").not.toHaveBeenCalled();
    expect(screen.getByRole("group", { name: "Ask an agent" }).textContent).toContain("the only part of the Map that uses a model");
    fireEvent.click(screen.getByRole("button", { name: "Send to an agent" }));
    await settle();
    expect(summarize).toHaveBeenCalledTimes(1);
    expect(String(summarize.mock.calls[0][1])).toContain("do not use any tool");
    expect(save.mock.calls.map((call) => call[1])).toEqual([".dream-command/map-summary.md"]);
    expect(String(save.mock.calls[0][2])).toContain("A short summary.");
  });

  it("offers no summary where there is no agent to ask, and shows a failure instead of saving", async () => {
    const view = render(<MapPanel repo="C:/work/repo" client={client()} />);
    await settle();
    expect(screen.queryByRole("button", { name: "Summarize this folder" })).toBeNull();
    view.unmount();
    const save = vi.fn(async (_root: string, _path: string, _text: string) => undefined);
    render(<MapPanel repo="C:/work/repo" client={client({ save, summarize: async () => { throw new Error("The agent asked to use Bash."); } })} />);
    await settle();
    fireEvent.click(screen.getByRole("button", { name: "Summarize this folder" }));
    await settle();
    fireEvent.click(screen.getByRole("button", { name: "Send to an agent" }));
    await settle();
    expect(screen.getByRole("alert").textContent).toBe("The agent asked to use Bash.");
    expect(save).not.toHaveBeenCalled();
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
