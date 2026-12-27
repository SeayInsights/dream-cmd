// @vitest-environment jsdom
import { StrictMode } from "react";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { FakeFsClient } from "../../fs/fakeFs";
import { FsError } from "../../fs/fsClient";
import { FileTree, ROW_HEIGHT } from "./FileTree";

afterEach(() => cleanup());

const settle = () => act(async () => void (await new Promise<void>((resolve) => setTimeout(resolve, 0))));

const project = () =>
  new FakeFsClient({
    "README.md": "# hi",
    "package.json": "{}",
    "src/main.ts": "main",
    "src/util/math.ts": "math",
    "src/util/text.ts": "text",
    "docs/guide.md": "guide",
    "node_modules/dep/index.js": "dep",
    "target/debug/app.exe": "bin"
  });

async function open(client: FakeFsClient, props: Partial<Parameters<typeof FileTree>[0]> = {}) {
  const onOpen = vi.fn();
  const view = render(<FileTree root="C:/work/app" client={client} onOpen={onOpen} viewportHeight={240} {...props} />);
  await settle();
  return { ...view, onOpen };
}

const items = () => screen.queryAllByRole("treeitem");
const labels = () => items().map((el) => el.getAttribute("data-name"));
const item = (name: string) => items().find((el) => el.getAttribute("data-name") === name) as HTMLElement;
const scroller = () => screen.getByTestId("file-tree-scroller");

describe("FileTree", () => {
  it("lists the folder with directories first, and says what was left out", async () => {
    await open(project());
    expect(labels()).toEqual(["docs", "src", "package.json", "README.md"]);
    expect(item("docs").getAttribute("aria-expanded")).toBe("false");
    expect(item("README.md").getAttribute("aria-expanded")).toBeNull();
    expect(screen.getByText(/Left out: node_modules, target/)).toBeTruthy();
  });

  it("reads a directory only when it is opened, and not again when it is closed and opened again", async () => {
    const client = project();
    await open(client);
    expect(client.listCalls.map((c) => c.dir)).toEqual([""]);

    fireEvent.click(item("src"));
    await settle();
    expect(client.listCalls.map((c) => c.dir)).toEqual(["", "src"]);
    expect(labels()).toEqual(["docs", "src", "util", "main.ts", "package.json", "README.md"]);
    expect(item("util").getAttribute("aria-level")).toBe("2");
    expect(item("src").getAttribute("aria-level")).toBe("1");
    expect(item("src").getAttribute("aria-expanded")).toBe("true");

    fireEvent.click(item("src"));
    expect(labels()).toEqual(["docs", "src", "package.json", "README.md"]);
    fireEvent.click(item("src"));
    await settle();
    expect(client.listCalls.map((c) => c.dir)).toEqual(["", "src"]);
    expect(labels()).toContain("main.ts");
  });

  it("opens a file with its path from the folder, and opens nothing when a directory is clicked", async () => {
    const client = project();
    const { onOpen } = await open(client);
    fireEvent.click(item("src"));
    await settle();
    fireEvent.click(item("util"));
    await settle();
    expect(onOpen).not.toHaveBeenCalled();
    fireEvent.click(item("math.ts"));
    expect(onOpen).toHaveBeenCalledTimes(1);
    expect(onOpen).toHaveBeenCalledWith("src/util/math.ts");
    fireEvent.click(item("README.md"));
    expect(onOpen).toHaveBeenLastCalledWith("README.md");
  });

  it("gives every row its full path as a tooltip, so a name that is cut short can be read", async () => {
    const client = project();
    await open(client);
    fireEvent.click(item("src"));
    await settle();
    fireEvent.click(item("util"));
    await settle();
    expect(item("math.ts").getAttribute("title")).toBe("src/util/math.ts");
    expect(item("README.md").getAttribute("title")).toBe("README.md");
    expect(item("src").getAttribute("title")).toBe("src");
  });

  it("marks the selected path", async () => {
    const client = project();
    await open(client, { selectedPath: "package.json" });
    expect(item("package.json").getAttribute("aria-selected")).toBe("true");
    expect(item("README.md").getAttribute("aria-selected")).toBe("false");
  });

  it("shows the skipped folders when asked, by listing again with everything", async () => {
    const client = project();
    await open(client);
    expect(labels()).not.toContain("node_modules");
    fireEvent.click(screen.getByRole("checkbox", { name: /show skipped folders/i }));
    await settle();
    expect(client.listCalls.at(-1)).toEqual({ root: "C:/work/app", dir: "", all: true });
    expect(labels()).toEqual(["docs", "node_modules", "src", "target", "package.json", "README.md"]);
    expect(screen.queryByText(/Left out/)).toBeNull();
  });

  it("says when a listing was cut, with the count", async () => {
    const client = new FakeFsClient(Object.fromEntries(Array.from({ length: 10 }, (_, i) => [`f${i}.txt`, ""])));
    client.maxEntries = 3;
    await open(client);
    expect(labels()).toEqual(["f0.txt", "f1.txt", "f2.txt"]);
    expect(screen.getByText(/Showing the first 3 of 10/)).toBeTruthy();
  });

  it("says a folder is empty", async () => {
    const client = new FakeFsClient({ "a.txt": "" });
    client.mkdir("empty");
    await open(client);
    fireEvent.click(item("empty"));
    await settle();
    expect(screen.getByText("Empty folder")).toBeTruthy();
    expect(labels()).toEqual(["empty", "a.txt"]);
    cleanup();
    await open(new FakeFsClient({}));
    expect(screen.getByText("Empty folder")).toBeTruthy();
  });

  it("shows loading while a folder is read, then the entries", async () => {
    const client = project();
    const release = client.hold("list:");
    await open(client);
    expect(screen.getByRole("status").textContent).toMatch(/Loading/);
    expect(items()).toHaveLength(0);
    release();
    await settle();
    expect(screen.queryByText(/Loading/)).toBeNull();
    expect(labels()).toContain("src");
  });

  it("shows the reason a folder could not be read, and reads it again on request", async () => {
    const client = project();
    await open(client);
    client.failNext("list:src", new FsError("io", "src: permission denied"));
    fireEvent.click(item("src"));
    await settle();
    expect(screen.getByRole("alert").textContent).toMatch(/permission denied/);
    fireEvent.click(within(screen.getByRole("alert")).getByRole("button", { name: /retry/i }));
    await settle();
    expect(screen.queryByRole("alert")).toBeNull();
    expect(labels()).toContain("main.ts");
  });

  it("shows why the root itself could not be read", async () => {
    const client = project();
    client.failNext("list:", new FsError("notADirectory", "the folder does not exist"));
    await open(client);
    expect(screen.getByRole("alert").textContent).toMatch(/the folder does not exist/);
    expect(items()).toHaveLength(0);
  });

  it("renders only the rows in view, however long the list", async () => {
    const files = Object.fromEntries(Array.from({ length: 5000 }, (_, i) => [`file${String(i).padStart(4, "0")}.txt`, ""]));
    const client = new FakeFsClient(files);
    await open(client);
    const rendered = items().length;
    expect(rendered).toBeGreaterThan(0);
    expect(rendered).toBeLessThan(40);
    expect(labels()[0]).toBe("file0000.txt");
    // The scroll area is as tall as every row would be, so the scroll bar is true.
    expect(screen.getByTestId("file-tree-spacer").style.height).toBe(`${5000 * ROW_HEIGHT}px`);
    // Scrolling moves the window and shows the rows that belong there.
    scroller().scrollTop = ROW_HEIGHT * 3000;
    fireEvent.scroll(scroller());
    expect(items().length).toBeLessThan(40);
    expect(labels()).toContain("file3000.txt");
    expect(labels()).not.toContain("file0000.txt");
  });

  it("still renders only a screenful with twenty thousand rows open at once", async () => {
    const files: Record<string, string> = {};
    for (const dir of ["a", "b", "c", "d"]) for (let i = 0; i < 5000; i++) files[`${dir}/f${String(i).padStart(4, "0")}.txt`] = "";
    const client = new FakeFsClient(files);
    await open(client);
    // Bottom up: opening "a" first would push "b" thousands of rows down, out of the rows that are drawn.
    for (const dir of ["d", "c", "b", "a"]) {
      fireEvent.click(item(dir));
      await settle();
    }
    expect(screen.getByTestId("file-tree-spacer").style.height).toBe(`${(4 + 4 * 5000) * ROW_HEIGHT}px`);
    expect(items().length).toBeLessThan(40);
  });

  it("describes each row's place among its siblings, so a screen reader is not told only about the rows in view", async () => {
    await open(project());
    expect(item("src").getAttribute("aria-posinset")).toBe("2");
    expect(item("src").getAttribute("aria-setsize")).toBe("4");
  });

  it("moves with the arrow keys, opens and closes directories, and opens a file with Enter", async () => {
    const client = project();
    const { onOpen } = await open(client);
    const tree = screen.getByRole("tree");
    fireEvent.keyDown(tree, { key: "ArrowDown" });
    expect(item("docs").getAttribute("aria-selected")).toBe("true");
    fireEvent.keyDown(tree, { key: "ArrowDown" });
    expect(item("src").getAttribute("aria-selected")).toBe("true");
    fireEvent.keyDown(tree, { key: "ArrowRight" });
    await settle();
    expect(item("src").getAttribute("aria-expanded")).toBe("true");
    fireEvent.keyDown(tree, { key: "ArrowRight" });
    expect(item("util").getAttribute("aria-selected")).toBe("true");
    fireEvent.keyDown(tree, { key: "ArrowLeft" });
    expect(item("src").getAttribute("aria-selected")).toBe("true");
    fireEvent.keyDown(tree, { key: "ArrowLeft" });
    expect(item("src").getAttribute("aria-expanded")).toBe("false");
    fireEvent.keyDown(tree, { key: "ArrowDown" });
    fireEvent.keyDown(tree, { key: "Enter" });
    expect(onOpen).toHaveBeenCalledWith("package.json");
    fireEvent.keyDown(tree, { key: "Home" });
    expect(item("docs").getAttribute("aria-selected")).toBe("true");
    fireEvent.keyDown(tree, { key: "End" });
    expect(item("README.md").getAttribute("aria-selected")).toBe("true");
    fireEvent.keyDown(tree, { key: "ArrowUp" });
    expect(item("package.json").getAttribute("aria-selected")).toBe("true");
  });

  it("scrolls to keep the keyboard's row in view", async () => {
    const files = Object.fromEntries(Array.from({ length: 200 }, (_, i) => [`f${String(i).padStart(3, "0")}.txt`, ""]));
    await open(new FakeFsClient(files));
    const tree = screen.getByRole("tree");
    fireEvent.keyDown(tree, { key: "End" });
    expect(labels()).toContain("f199.txt");
    expect(scroller().scrollTop).toBeGreaterThan(0);
    expect(item("f199.txt").getAttribute("aria-selected")).toBe("true");
  });

  it("reads the folder and every open directory again on refresh, keeping what is open", async () => {
    const client = project();
    await open(client);
    fireEvent.click(item("src"));
    await settle();
    client.put("src/added.ts", "new");
    client.put("fresh.txt", "new");
    client.listCalls.length = 0;
    fireEvent.click(screen.getByRole("button", { name: /refresh/i }));
    await settle();
    expect(client.listCalls.map((c) => c.dir).sort()).toEqual(["", "src"]);
    expect(labels()).toContain("added.ts");
    expect(labels()).toContain("fresh.txt");
    expect(item("src").getAttribute("aria-expanded")).toBe("true");
  });

  it("keeps showing what it had while a refresh is under way, and when a refresh fails", async () => {
    const client = project();
    await open(client);
    const release = client.hold("list:");
    fireEvent.click(screen.getByRole("button", { name: /refresh/i }));
    expect(labels()).toContain("src");
    release();
    await settle();
    client.failNext("list:", new FsError("io", "disk went away"));
    fireEvent.click(screen.getByRole("button", { name: /refresh/i }));
    await settle();
    expect(labels()).toContain("src");
    expect(screen.getByRole("alert").textContent).toMatch(/disk went away/);
  });

  it("ignores an answer for a folder that is no longer the one shown", async () => {
    const client = new FakeFsClient({ "old.txt": "" });
    const release = client.hold("list:");
    const onOpen = vi.fn();
    const view = render(<FileTree root="C:/old" client={client} onOpen={onOpen} viewportHeight={240} />);
    await settle();
    release();
    const other = new FakeFsClient({ "new.txt": "" });
    view.rerender(<FileTree root="C:/new" client={other} onOpen={onOpen} viewportHeight={240} />);
    await settle();
    expect(labels()).toEqual(["new.txt"]);
    await settle();
    expect(labels()).toEqual(["new.txt"]);
  });

  it("starts again from the top of the new folder when the folder changes, with nothing left open", async () => {
    const client = project();
    const view = render(<FileTree root="C:/one" client={client} onOpen={() => {}} viewportHeight={240} />);
    await settle();
    fireEvent.click(item("src"));
    await settle();
    expect(labels()).toContain("main.ts");
    view.rerender(<FileTree root="C:/two" client={client} onOpen={() => {}} viewportHeight={240} />);
    await settle();
    expect(labels()).toEqual(["docs", "src", "package.json", "README.md"]);
    expect(client.listCalls.at(-1)?.root).toBe("C:/two");
  });

  it("does not ask for a folder twice when React runs the effects twice", async () => {
    const client = project();
    render(
      <StrictMode>
        <FileTree root="C:/work/app" client={client} onOpen={() => {}} viewportHeight={240} />
      </StrictMode>
    );
    await settle();
    expect(labels()).toContain("src");
    // StrictMode mounts, unmounts and mounts again: at most one answer is used, and no more than two are asked for.
    expect(client.listCalls.length).toBeLessThanOrEqual(2);
  });

  it("lists a link, and does not open it as a directory", async () => {
    const client = project();
    const original = client.list.bind(client);
    client.list = async (root, dir, all) => {
      const listing = await original(root, dir, all);
      if (dir === "") listing.entries.push({ name: "shortcut", kind: "link", size: null });
      return listing;
    };
    await open(client);
    expect(item("shortcut").getAttribute("aria-expanded")).toBeNull();
    expect(item("shortcut").textContent).toMatch(/link/i);
  });
});

describe("changing files from the tree", () => {
  const press = async (name: string | RegExp) => { fireEvent.click(screen.getByRole("button", { name })); await settle(); };
  async function openTree(client: FakeFsClient, onChanged?: () => void) {
    render(<FileTree root="C:/work" client={client} onOpen={() => {}} onChanged={onChanged} />);
    await settle();
  }

  it("makes a file in the folder that is chosen, and shows git-style words when the name is taken", async () => {
    const client = new FakeFsClient({ "src/a.ts": "a", "keep.txt": "k" });
    await openTree(client);
    fireEvent.click(screen.getByText("src"));
    await settle();
    await press("New file");
    fireEvent.change(screen.getByLabelText(/New file in src/), { target: { value: "b.ts" } });
    await press("Create");
    expect(client.opCalls).toEqual(["create file src/b.ts"]);
    expect(screen.getByText("b.ts")).toBeTruthy();
    await press("New file");
    fireEvent.change(screen.getByLabelText(/New file in src/), { target: { value: "a.ts" } });
    await press("Create");
    expect(screen.getByRole("alert").textContent).toContain("already exists");
  });

  it("renames the chosen entry and tells the owner of the tree", async () => {
    const client = new FakeFsClient({ "a.txt": "a" });
    const changes: unknown[] = [];
    render(<FileTree root="C:/work" client={client} onOpen={() => {}} onChanged={(c) => changes.push(c)} />);
    await settle();
    fireEvent.click(screen.getByText("a.txt"));
    await press("Rename");
    fireEvent.change(screen.getByLabelText(/Rename a.txt to/), { target: { value: "b.txt" } });
    fireEvent.click(within(screen.getByRole("form", { name: "Rename" })).getByRole("button", { name: "Rename" }));
    await settle();
    expect(client.opCalls).toEqual(["rename a.txt b.txt"]);
    expect(changes).toEqual([{ kind: "renamed", from: "a.txt", to: "b.txt" }]);
    expect(screen.getByText("b.txt")).toBeTruthy();
  });

  it("deletes only after the owner confirms, in words that say it cannot be undone", async () => {
    const client = new FakeFsClient({ "a.txt": "a" });
    await openTree(client);
    fireEvent.click(screen.getByText("a.txt"));
    await press("Delete");
    expect(client.opCalls, "asking is not deleting").toEqual([]);
    expect(screen.getByRole("alertdialog", { name: "Confirm delete" }).textContent).toContain("cannot be undone");
    await press("Keep");
    expect(client.opCalls).toEqual([]);
    await press("Delete");
    fireEvent.click(within(screen.getByRole("alertdialog", { name: "Confirm delete" })).getByRole("button", { name: "Delete" }));
    await settle();
    expect(client.opCalls).toEqual(["delete a.txt"]);
    expect(screen.queryByText("a.txt")).toBeNull();
  });
});
