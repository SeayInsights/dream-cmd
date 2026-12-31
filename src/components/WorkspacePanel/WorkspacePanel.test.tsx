// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeAll, describe, expect, it, vi } from "vitest";
import { FakeFsClient } from "../../fs/fakeFs";
import { FakeGitClient } from "../GitPanel/fakeGit";
import { FakeReviewClient } from "../ReviewPanel/fakeReview";
import type { GitWorktrees, ReviewChanges } from "../ReviewPanel";
import type { GitStatus } from "../GitPanel";
import { FakePtyClient } from "../Terminal/fakePty";
import { WorkspacePanel } from "./WorkspacePanel";

// xterm asks the page for facts jsdom does not have (see Terminal.test.tsx): these answer "none".
beforeAll(() => {
  window.matchMedia ??= ((query: string) => ({
    matches: false,
    media: query,
    onchange: null,
    addEventListener: () => {},
    removeEventListener: () => {},
    addListener: () => {},
    removeListener: () => {},
    dispatchEvent: () => false
  })) as unknown as typeof window.matchMedia;
  globalThis.ResizeObserver ??= class {
    observe() {}
    unobserve() {}
    disconnect() {}
  } as unknown as typeof ResizeObserver;
});

afterEach(() => cleanup());

const settle = () => act(async () => void (await new Promise<void>((resolve) => setTimeout(resolve, 0))));

const emptyStatus: GitStatus = {
  branch: { head: "main", detached: false, oid: "a".repeat(40), upstream: null, ahead: null, behind: null },
  files: [],
  truncated: false,
  total: 0,
  notices: []
};

const HEAD = "b".repeat(40);
const listing: GitWorktrees = {
  worktrees: [
    { path: "C:/work", head: "a".repeat(40), branch: "main", detached: false, bare: false, main: true, locked: false, prunable: false },
    { path: "C:/work-wo", head: HEAD, branch: "wo-1", detached: false, bare: false, main: false, locked: false, prunable: false }
  ],
  branches: ["main", "wo-1"],
  truncated: false,
  defaultBase: "main",
  notices: []
};
const oneChange: ReviewChanges = {
  base: "main",
  baseRef: "refs/heads/main",
  mergeBase: "a".repeat(40),
  head: HEAD,
  branch: "wo-1",
  ahead: 1,
  behind: 0,
  files: [{ path: "a.txt", status: "M", added: 1, removed: 1, binary: false, textName: true }],
  truncated: false,
  total: 1,
  uncommitted: 0,
  notices: []
};

function clients() {
  return {
    fs: new FakeFsClient({ "README.md": "# one\n" }),
    git: new FakeGitClient(emptyStatus),
    pty: new FakePtyClient(),
    review: new FakeReviewClient({
      worktrees: listing,
      changes: { "C:/work-wo|main": oneChange },
      diffs: { [`C:/work-wo|main|${HEAD}|a.txt`]: { text: "@@ -1 +1 @@\n-a\n+b\n", truncated: false, binary: false, notices: [] } }
    })
  };
}

const tab = (name: RegExp) => screen.getByRole("tab", { name });
const panelOf0 = (panels: HTMLElement[], name: RegExp) => panels.find((el) => el.id === tab(name).getAttribute("aria-controls"))!;
const openFolder = (path: string) => {
  fireEvent.change(screen.getByRole("textbox", { name: /folder/i }), { target: { value: path } });
  fireEvent.click(screen.getByRole("button", { name: /^open$/i }));
};

describe("WorkspacePanel", () => {
  it("offers Files, Changes, Review and Terminal as tabs, with Files showing first and nothing else started", async () => {
    const c = clients();
    render(<WorkspacePanel fs={c.fs} git={c.git} pty={c.pty} />);
    await settle();
    expect(screen.getAllByRole("tab").map((el) => el.getAttribute("aria-label"))).toEqual(["Files", "Changes", "Review", "Map", "Terminal"]);
    expect(tab(/^files$/i).getAttribute("aria-selected")).toBe("true");
    expect(tab(/^changes$/i).getAttribute("aria-selected")).toBe("false");
    // a terminal is a process: none starts until the owner asks for one
    expect(c.pty.spawns).toHaveLength(0);
    expect(c.git.statusCalls).toHaveLength(0);
    expect(c.review.worktreeCalls).toHaveLength(0);
  });

  it("says Changes needs a folder, and asks git nothing, while none is open", async () => {
    const c = clients();
    render(<WorkspacePanel fs={c.fs} git={c.git} pty={c.pty} />);
    fireEvent.click(tab(/^changes$/i));
    await settle();
    expect(screen.getByText(/open a folder in files first/i)).toBeTruthy();
    expect(c.git.statusCalls).toHaveLength(0);
  });

  it("shows the changed files of the folder opened in Files", async () => {
    const c = clients();
    render(<WorkspacePanel fs={c.fs} git={c.git} pty={c.pty} />);
    openFolder("C:/work");
    await settle();
    fireEvent.click(tab(/^changes$/i));
    await settle();
    expect(c.git.statusCalls).toEqual(["C:/work"]);
    expect(screen.queryByText(/open a folder in files first/i)).toBeNull();
  });

  it("routes a registered project folder to Files and Changes while keeping an existing terminal alive", async () => {
    const c = clients();
    const result = vi.fn();
    const view = render(<WorkspacePanel fs={c.fs} git={c.git} pty={c.pty} initialRoot="C:/one" onRootRequestResult={result} />);
    fireEvent.click(tab(/^terminal$/i));
    await settle();
    expect(c.pty.spawns[0].options.cwd).toBe("C:/one");
    view.rerender(<WorkspacePanel fs={c.fs} git={c.git} pty={c.pty} initialRoot="C:/one" requestedRoot={{ path: "C:/two", sequence: 1 }} onRootRequestResult={result} />);
    await settle();
    expect(result).toHaveBeenCalledWith(1, true);
    expect(tab(/^files$/i).getAttribute("aria-selected")).toBe("true");
    fireEvent.click(tab(/^changes$/i));
    await settle();
    expect(c.git.statusCalls).toContain("C:/two");
    fireEvent.click(tab(/^terminal$/i));
    expect(c.pty.spawns).toHaveLength(1);
    expect(c.pty.handles[0].kills).toBe(0);
  });

  it("starts the terminal in the open folder when its tab is first opened, and only then", async () => {
    const c = clients();
    render(<WorkspacePanel fs={c.fs} git={c.git} pty={c.pty} />);
    openFolder("C:/work");
    await settle();
    expect(c.pty.spawns).toHaveLength(0);
    fireEvent.click(tab(/^terminal$/i));
    await settle();
    expect(c.pty.spawns).toHaveLength(1);
    expect(c.pty.spawns[0].options.cwd).toBe("C:/work");
  });

  it("closes the whole terminal when its last tab is closed, and opening it again starts a fresh shell", async () => {
    const c = clients();
    render(<WorkspacePanel fs={c.fs} git={c.git} pty={c.pty} initialRoot="C:/work" />);
    fireEvent.click(tab(/^terminal$/i));
    await settle();
    fireEvent.click(screen.getByRole("button", { name: "Close Terminal 1" }));
    await settle();
    expect(c.pty.handles[0].kills).toBe(1);
    expect(screen.queryByText(/No terminal is open/)).toBeNull();
    expect(tab(/^files$/i).getAttribute("aria-selected")).toBe("true");
    fireEvent.click(tab(/^terminal$/i));
    await settle();
    expect(c.pty.spawns).toHaveLength(2);
  });

  it("does not end the terminal's session when the folder changes afterwards", async () => {
    const c = clients();
    render(<WorkspacePanel fs={c.fs} git={c.git} pty={c.pty} initialRoot="C:/one" />);
    fireEvent.click(tab(/^terminal$/i));
    await settle();
    fireEvent.click(tab(/^files$/i));
    openFolder("C:/two");
    await settle();
    fireEvent.click(tab(/^terminal$/i));
    await settle();
    expect(c.pty.spawns).toHaveLength(1);
    expect(c.pty.spawns[0].options.cwd).toBe("C:/one");
    expect(c.pty.handles[0].kills).toBe(0);
  });

  it("starts the terminal without a folder too, in the shell's own default", async () => {
    const c = clients();
    render(<WorkspacePanel fs={c.fs} git={c.git} pty={c.pty} />);
    fireEvent.click(tab(/^terminal$/i));
    await settle();
    expect(c.pty.spawns).toHaveLength(1);
    expect(c.pty.spawns[0].options.cwd).toBeUndefined();
  });

  it("keeps the terminal's session running while another tab is showing, and does not start a second", async () => {
    const c = clients();
    render(<WorkspacePanel fs={c.fs} git={c.git} pty={c.pty} />);
    fireEvent.click(tab(/^terminal$/i));
    await settle();
    fireEvent.click(tab(/^files$/i));
    await settle();
    fireEvent.click(tab(/^terminal$/i));
    await settle();
    expect(c.pty.spawns).toHaveLength(1);
    expect(c.pty.handles[0].kills).toBe(0);
  });

  it("hides the tabs that are not showing from the page and from the keyboard, not only from sight", async () => {
    const c = clients();
    render(<WorkspacePanel fs={c.fs} git={c.git} pty={c.pty} />);
    fireEvent.click(tab(/^terminal$/i));
    await settle();
    // every tab names a panel that exists, shown or not
    const panels = screen.getAllByRole("tabpanel", { hidden: true });
    // the five of the workspace (Files, Changes, Review, Map, Terminal) and the terminals open in its dock
    expect(panels).toHaveLength(6);
    expect(panelOf0(panels, /^review$/i).hidden).toBe(true);
    const panelOf = (name: RegExp) => panels.find((el) => el.id === tab(name).getAttribute("aria-controls"))!;
    expect(panelOf(/^files$/i).hidden).toBe(false);
    expect(panelOf(/^changes$/i).hidden).toBe(true);
    expect(panelOf(/^terminal$/i).hidden).toBe(false);
    expect(screen.getByRole("separator", { name: "Resize terminal" })).toBeTruthy();
  });

  it("does not keep a git watcher running for the Changes tab while it is not showing", async () => {
    const c = clients();
    render(<WorkspacePanel fs={c.fs} git={c.git} pty={c.pty} initialRoot="C:/work" />);
    fireEvent.click(tab(/^changes$/i));
    await settle();
    expect(c.git.watching).toBe(1);
    fireEvent.click(tab(/^files$/i));
    await settle();
    expect(c.git.watching).toBe(0);
  });

  it("drops the git watcher when the whole panel is hidden, not only when another tab is chosen, and reads again when shown", async () => {
    const c = clients();
    const { rerender } = render(<WorkspacePanel fs={c.fs} git={c.git} pty={c.pty} initialRoot="C:/work" shown />);
    fireEvent.click(tab(/^changes$/i));
    await settle();
    expect(c.git.watching).toBe(1);
    rerender(<WorkspacePanel fs={c.fs} git={c.git} pty={c.pty} initialRoot="C:/work" shown={false} />);
    await settle();
    expect(c.git.watching).toBe(0);
    rerender(<WorkspacePanel fs={c.fs} git={c.git} pty={c.pty} initialRoot="C:/work" shown />);
    await settle();
    expect(c.git.watching).toBe(1);
  });

  it("keeps an open file's unsaved text while another tab is showing", async () => {
    const c = clients();
    render(<WorkspacePanel fs={c.fs} git={c.git} pty={c.pty} initialRoot="C:/work" />);
    await settle();
    fireEvent.click(screen.getAllByRole("treeitem").find((el) => el.getAttribute("data-name") === "README.md")!);
    await settle();
    fireEvent.click(tab(/^terminal$/i));
    await settle();
    fireEvent.click(tab(/^files$/i));
    await settle();
    expect(document.querySelector(".cm-content")?.textContent).toContain("# one");
  });

  it("moves between tabs with the arrow keys, Home and End, and only the showing tab is in the tab order", async () => {
    const c = clients();
    render(<WorkspacePanel fs={c.fs} git={c.git} pty={c.pty} />);
    const files = tab(/^files$/i);
    files.focus();
    expect(files.getAttribute("tabindex")).toBe("0");
    expect(tab(/^changes$/i).getAttribute("tabindex")).toBe("-1");
    fireEvent.keyDown(files, { key: "ArrowRight" });
    expect(tab(/^changes$/i).getAttribute("aria-selected")).toBe("true");
    expect(document.activeElement).toBe(tab(/^changes$/i));
    fireEvent.keyDown(tab(/^changes$/i), { key: "End" });
    expect(tab(/^terminal$/i).getAttribute("aria-selected")).toBe("true");
    fireEvent.keyDown(tab(/^terminal$/i), { key: "ArrowRight" });
    expect(tab(/^files$/i).getAttribute("aria-selected")).toBe("true");
    fireEvent.keyDown(tab(/^files$/i), { key: "ArrowLeft" });
    expect(tab(/^terminal$/i).getAttribute("aria-selected")).toBe("true");
    fireEvent.keyDown(tab(/^terminal$/i), { key: "Home" });
    expect(tab(/^files$/i).getAttribute("aria-selected")).toBe("true");
  });

  it("says Review needs a folder, and reads nothing, while none is open", async () => {
    const c = clients();
    render(<WorkspacePanel fs={c.fs} git={c.git} pty={c.pty} review={c.review} />);
    fireEvent.click(tab(/^review$/i));
    await settle();
    const panels = screen.getAllByRole("tabpanel");
    expect(panels).toHaveLength(1);
    expect(panels[0].textContent).toBe("Open a folder in Files first.");
    expect(c.review.worktreeCalls).toHaveLength(0);
  });

  it("reads the worktrees of the open folder when Review is first shown, and not before", async () => {
    const c = clients();
    render(<WorkspacePanel fs={c.fs} git={c.git} pty={c.pty} review={c.review} initialRoot="C:/work" />);
    await settle();
    expect(c.review.worktreeCalls).toHaveLength(0);
    fireEvent.click(tab(/^review$/i));
    await settle();
    expect(c.review.worktreeCalls).toEqual(["C:/work"]);
    expect(c.review.changeCalls).toEqual([{ repo: "C:/work-wo", base: "main" }]);
    expect(screen.getByRole("region", { name: "Review" })).toBeTruthy();
  });

  it("keeps Review, and the files marked as read in it, while another tab is shown", async () => {
    const c = clients();
    render(<WorkspacePanel fs={c.fs} git={c.git} pty={c.pty} review={c.review} initialRoot="C:/work" />);
    fireEvent.click(tab(/^review$/i));
    await settle();
    fireEvent.click(screen.getByRole("button", { name: "Mark reviewed" }));
    fireEvent.click(tab(/^files$/i));
    await settle();
    fireEvent.click(tab(/^review$/i));
    await settle();
    expect(screen.getByRole("button", { name: "Reviewed: undo" })).toBeTruthy();
    // kept, not read again
    expect(c.review.worktreeCalls).toHaveLength(1);
  });

  it("tells the caller the folder when one is opened, so it can be remembered", async () => {
    const c = clients();
    const onRootChange = vi.fn();
    render(<WorkspacePanel fs={c.fs} git={c.git} pty={c.pty} onRootChange={onRootChange} />);
    openFolder("C:/work");
    await settle();
    expect(onRootChange).toHaveBeenLastCalledWith("C:/work");
  });

  it("opens the folder it is given at the start, in the Files, Changes, Review and Terminal tabs", async () => {
    const c = clients();
    render(<WorkspacePanel fs={c.fs} git={c.git} pty={c.pty} review={c.review} initialRoot="C:/work" />);
    await settle();
    expect((screen.getByRole("textbox", { name: /folder/i }) as HTMLInputElement).value).toBe("C:/work");
    fireEvent.click(tab(/^changes$/i));
    await settle();
    expect(c.git.statusCalls).toEqual(["C:/work"]);
    fireEvent.click(tab(/^review$/i));
    await settle();
    expect(c.review.worktreeCalls).toEqual(["C:/work"]);
    fireEvent.click(tab(/^terminal$/i));
    await settle();
    expect(c.pty.spawns[0].options.cwd).toBe("C:/work");
  });
});
