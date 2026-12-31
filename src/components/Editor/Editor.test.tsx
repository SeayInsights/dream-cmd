// @vitest-environment jsdom
import { StrictMode } from "react";
import { act, cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, it, vi } from "vitest";
import { FakeFsClient } from "../../fs/fakeFs";
import { FsError } from "../../fs/fsClient";
import { Editor, type EditorProps } from "./Editor";

afterEach(() => cleanup());

const settle = () => act(async () => void (await new Promise<void>((resolve) => setTimeout(resolve, 0))));

type Request = NonNullable<EditorProps["openRequest"]>;
let nonce = 0;
const request = (path: string): Request => ({ path, nonce: ++nonce });

interface Harness {
  client: FakeFsClient;
  view: ReturnType<typeof render>;
  open: (path: string) => Promise<void>;
  props: Required<Pick<EditorProps, "root">> & { onActiveChange: ReturnType<typeof vi.fn>; onDirtyChange: ReturnType<typeof vi.fn> };
}

async function mount(files: Record<string, string> = {}, root = "C:/work/app"): Promise<Harness> {
  const client = new FakeFsClient(files);
  const props = { root, onActiveChange: vi.fn(), onDirtyChange: vi.fn() };
  const view = render(<Editor client={client} openRequest={null} {...props} />);
  const open = async (path: string) => {
    view.rerender(<Editor client={client} openRequest={request(path)} {...props} />);
    await settle();
  };
  await settle();
  return { client, view, open, props };
}

const cm = () => document.querySelectorAll(".cm-editor");
const live = () => EditorView.findFromDOM(document.querySelector(".cm-editor") as HTMLElement) as EditorView;
const text = () => live().state.doc.toString();
// Edits go through CodeMirror's own dispatch, inside act so that React has rendered what the editor reported.
const edit = (spec: Parameters<EditorView["dispatch"]>[0]) =>
  act(() => {
    live().dispatch(spec);
  });
const type = (insert: string, at?: number) => {
  const from = at ?? live().state.selection.main.head;
  edit({ changes: { from, insert }, selection: { anchor: from + insert.length } });
};
const tabs = () => screen.queryAllByRole("tab");
const tab = (name: string) => tabs().find((t) => t.textContent?.includes(name)) as HTMLElement;
const saveButton = () => screen.getByRole("button", { name: /^(save|saving…)$/i }) as HTMLButtonElement;
const pressSave = () => fireEvent.keyDown(document.querySelector(".cm-content") as HTMLElement, { key: "s", ctrlKey: true });

describe("Editor", () => {
  it("says what to do when nothing is open", async () => {
    await mount();
    expect(screen.getByText(/open a file/i)).toBeTruthy();
    expect(tabs()).toHaveLength(0);
  });

  it("opens a file in a tab and shows its text", async () => {
    const { open } = await mount({ "src/main.ts": "const a = 1;\n" });
    await open("src/main.ts");
    expect(tabs().map((t) => t.textContent)).toEqual(["main.ts"]);
    expect(tab("main.ts").getAttribute("aria-selected")).toBe("true");
    expect(tab("main.ts").getAttribute("title")).toBe("src/main.ts");
    expect(text()).toBe("const a = 1;\n");
  });

  it("shows loading while a file is read", async () => {
    const { client, open } = await mount({ "a.txt": "A" });
    const release = client.hold("read:a.txt");
    await open("a.txt");
    expect(screen.getByText(/Loading/).closest("[role=status]")).not.toBeNull();
    release();
    await settle();
    expect(screen.queryByText(/Loading/)).toBeNull();
    expect(text()).toBe("A");
  });

  it("holds one live editor however many files are open, and gives each tab back its text and its cursor", async () => {
    const { open } = await mount({ "a.txt": "alpha\nbeta\n", "b.txt": "gamma\ndelta\n", "c.txt": "epsilon" });
    await open("a.txt");
    type(" EDIT", 5);
    edit({ selection: { anchor: 8, head: 8 } });
    await open("b.txt");
    await open("c.txt");
    expect(tabs()).toHaveLength(3);
    expect(cm()).toHaveLength(1);
    expect(text()).toBe("epsilon");

    fireEvent.click(tab("a.txt"));
    await settle();
    expect(cm()).toHaveLength(1);
    expect(text()).toBe("alpha EDIT\nbeta\n");
    expect(live().state.selection.main.head).toBe(8);

    fireEvent.click(tab("b.txt"));
    await settle();
    expect(text()).toBe("gamma\ndelta\n");
    expect(live().state.selection.main.head).toBe(0);
  });

  it("switches CodeMirror's color mode without losing unsaved text or the live editor", async () => {
    document.documentElement.dataset.theme = "dark";
    const { open } = await mount({ "a.txt": "original" });
    await open("a.txt");
    const editor = live();
    type(" edited", 8);
    expect(editor.state.facet(EditorView.darkTheme)).toBe(true);

    document.documentElement.dataset.theme = "light";
    await settle();
    expect(live()).toBe(editor);
    expect(editor.state.facet(EditorView.darkTheme)).toBe(false);
    expect(text()).toBe("original edited");
    expect(within(tab("a.txt")).getByLabelText(/unsaved/i)).toBeTruthy();

    document.documentElement.dataset.theme = "dark";
    await settle();
    expect(editor.state.facet(EditorView.darkTheme)).toBe(true);
  });

  it("opens a file that is already open by showing its tab, and reads it once", async () => {
    const { client, open } = await mount({ "a.txt": "A", "b.txt": "B" });
    await open("a.txt");
    await open("b.txt");
    await open("a.txt");
    expect(tabs()).toHaveLength(2);
    expect(tab("a.txt").getAttribute("aria-selected")).toBe("true");
    expect(client.readCalls.map((c) => c.path)).toEqual(["a.txt", "b.txt"]);
  });

  it("does not read a file twice when React runs the effects twice", async () => {
    const client = new FakeFsClient({ "a.txt": "A" });
    const view = render(
      <StrictMode>
        <Editor root="C:/x" client={client} openRequest={null} />
      </StrictMode>
    );
    view.rerender(
      <StrictMode>
        <Editor root="C:/x" client={client} openRequest={request("a.txt")} />
      </StrictMode>
    );
    await settle();
    expect(client.readCalls).toHaveLength(1);
    expect(tabs()).toHaveLength(1);
    expect(cm()).toHaveLength(1);
  });

  it("names the language in the status bar, and the cursor's line and column", async () => {
    const { open } = await mount({ "a.ts": "let x = 1;\nlet y = 2;\n", "notes.xyz": "plain" });
    await open("a.ts");
    expect(screen.getByText("TypeScript")).toBeTruthy();
    edit({ selection: { anchor: 14 } });
    await settle();
    expect(screen.getByText("Ln 2, Col 4")).toBeTruthy();
    await open("notes.xyz");
    expect(screen.getByText("Plain text")).toBeTruthy();
  });

  it("marks a tab unsaved at the first edit and saves the text exactly, naming the version it read", async () => {
    const { client, open } = await mount({ "a.txt": "one\ntwo\n" });
    await open("a.txt");
    expect(tab("a.txt").textContent).not.toMatch(/unsaved/i);
    expect(saveButton().disabled).toBe(true);
    type("ONE ", 0);
    expect(within(tab("a.txt")).getByLabelText(/unsaved/i)).toBeTruthy();
    expect(saveButton().disabled).toBe(false);

    fireEvent.click(saveButton());
    await settle();
    // "8-1": the fake's version of the 8-character file as first read.
    expect(client.writeCalls).toEqual([{ root: "C:/work/app", path: "a.txt", text: "ONE one\ntwo\n", bom: false, expectedVersion: "8-1" }]);
    expect(client.textOf("a.txt")).toBe("ONE one\ntwo\n");
    expect(within(tab("a.txt")).queryByLabelText(/unsaved/i)).toBeNull();
    expect(saveButton().disabled).toBe(true);
  });

  it("says what was saved, so a save is not only a dot going away", async () => {
    const { open } = await mount({ "a.txt": "x" });
    await open("a.txt");
    type("1");
    expect(screen.getByRole("status", { name: "Editor activity" }).textContent).toBe("");
    pressSave();
    await settle();
    expect(screen.getByRole("status", { name: "Editor activity" }).textContent).toBe("Saved a.txt");
  });

  it("saves with Ctrl+S, and a second save uses the version the first one gave back", async () => {
    const { client, open } = await mount({ "a.txt": "x" });
    await open("a.txt");
    type("1");
    pressSave();
    await settle();
    type("2");
    pressSave();
    await settle();
    expect(client.textOf("a.txt")).toBe("12x");
    expect(client.writeCalls).toHaveLength(2);
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("does nothing on Save when nothing was changed", async () => {
    const { client, open } = await mount({ "a.txt": "x" });
    await open("a.txt");
    pressSave();
    await settle();
    expect(client.writeCalls).toHaveLength(0);
  });

  it("opens a Windows file with LF in the editor and saves it back with CRLF on every line, mark included", async () => {
    const client = new FakeFsClient();
    client.put("win.txt", "one\r\ntwo\r\n", true);
    const props = { root: "C:/w", onActiveChange: vi.fn(), onDirtyChange: vi.fn() };
    const view = render(<Editor client={client} openRequest={null} {...props} />);
    view.rerender(<Editor client={client} openRequest={request("win.txt")} {...props} />);
    await settle();
    expect(text()).toBe("one\ntwo\n");
    expect(screen.getByText("CRLF")).toBeTruthy();
    expect(screen.getByText(/UTF-8 \(BOM\)/)).toBeTruthy();
    type("three\n", 8);
    pressSave();
    await settle();
    expect(client.textOf("win.txt")).toBe("one\r\ntwo\r\nthree\r\n");
    expect(client.bomOf("win.txt")).toBe(true);
  });

  it("opens and saves an unchanged-but-saved file without altering a byte", async () => {
    const client = new FakeFsClient();
    const original = "a\r\nb\r\n\r\nlast line without a newline";
    client.put("w.txt", original);
    const props = { root: "C:/w", onActiveChange: vi.fn(), onDirtyChange: vi.fn() };
    const view = render(<Editor client={client} openRequest={null} {...props} />);
    view.rerender(<Editor client={client} openRequest={request("w.txt")} {...props} />);
    await settle();
    type("x", 0);
    edit({ changes: { from: 0, to: 1, insert: "" } });
    pressSave();
    await settle();
    expect(client.textOf("w.txt")).toBe(original);
  });

  it("opens a file with mixed line endings read-only, says why, and does not save it", async () => {
    const client = new FakeFsClient();
    client.put("mix.txt", "a\r\nb\nc");
    const props = { root: "C:/w", onActiveChange: vi.fn(), onDirtyChange: vi.fn() };
    const view = render(<Editor client={client} openRequest={null} {...props} />);
    view.rerender(<Editor client={client} openRequest={request("mix.txt")} {...props} />);
    await settle();
    expect(screen.getByText(/mixes line endings/i)).toBeTruthy();
    expect(live().state.readOnly).toBe(true);
    expect(saveButton().disabled).toBe(true);
    pressSave();
    await settle();
    expect(client.writeCalls).toHaveLength(0);
  });

  it("refuses to save over a file that changed on disk, keeps the edits, and offers to reload or overwrite", async () => {
    const { client, open } = await mount({ "a.txt": "original" });
    await open("a.txt");
    type("my edit ", 0);
    client.changeBehindBack("a.txt", "someone else's text");
    pressSave();
    await settle();
    const alert = screen.getByRole("alert");
    expect(alert.textContent).toMatch(/changed on disk/i);
    expect(client.textOf("a.txt")).toBe("someone else's text");
    expect(text()).toBe("my edit original");
    expect(within(tab("a.txt")).getByLabelText(/unsaved/i)).toBeTruthy();
    expect(within(alert).getByRole("button", { name: /reload from disk/i })).toBeTruthy();
    expect(within(alert).getByRole("button", { name: /overwrite/i })).toBeTruthy();
  });

  it("reloads the disk's text, discarding the edits, when asked to after a conflict", async () => {
    const { client, open } = await mount({ "a.txt": "original" });
    await open("a.txt");
    type("my edit ", 0);
    client.changeBehindBack("a.txt", "someone else's text");
    pressSave();
    await settle();
    fireEvent.click(screen.getByRole("button", { name: /reload from disk/i }));
    await settle();
    expect(text()).toBe("someone else's text");
    expect(screen.queryByRole("alert")).toBeNull();
    expect(within(tab("a.txt")).queryByLabelText(/unsaved/i)).toBeNull();
    // and the next save works from the new version
    type("!", 0);
    pressSave();
    await settle();
    expect(client.textOf("a.txt")).toBe("!someone else's text");
  });

  it("overwrites the disk's text with the edits when asked to after a conflict", async () => {
    const { client, open } = await mount({ "a.txt": "original" });
    await open("a.txt");
    type("my edit ", 0);
    client.changeBehindBack("a.txt", "someone else's text");
    pressSave();
    await settle();
    fireEvent.click(screen.getByRole("button", { name: /overwrite/i }));
    await settle();
    expect(client.textOf("a.txt")).toBe("my edit original");
    expect(screen.queryByRole("alert")).toBeNull();
    expect(within(tab("a.txt")).queryByLabelText(/unsaved/i)).toBeNull();
  });

  it("shows any other reason a save failed, keeps the edits, and lets the message be dismissed", async () => {
    const { client, open } = await mount({ "a.txt": "x" });
    await open("a.txt");
    type("y");
    client.failNext("write:a.txt", new FsError("readOnly", "\"a.txt\" is read-only"));
    pressSave();
    await settle();
    expect(screen.getByRole("alert").textContent).toMatch(/read-only/);
    expect(within(screen.getByRole("alert")).queryByRole("button", { name: /overwrite/i })).toBeNull();
    expect(within(tab("a.txt")).getByLabelText(/unsaved/i)).toBeTruthy();
    fireEvent.click(within(screen.getByRole("alert")).getByRole("button", { name: /dismiss/i }));
    expect(screen.queryByRole("alert")).toBeNull();
    // Saving again after the cause is gone works.
    pressSave();
    await settle();
    expect(client.textOf("a.txt")).toBe("yx");
  });

  it("stays unsaved when the text changes while a save is under way", async () => {
    const { client, open } = await mount({ "a.txt": "x" });
    await open("a.txt");
    type("1");
    const release = client.hold("write:a.txt");
    pressSave();
    await settle();
    expect(saveButton().getAttribute("aria-label")).toMatch(/saving/i);
    type("2");
    release();
    await settle();
    expect(client.textOf("a.txt")).toBe("1x");
    expect(text()).toBe("12x");
    expect(within(tab("a.txt")).getByLabelText(/unsaved/i)).toBeTruthy();
  });

  it("saves a file once even when Save is pressed again while it is being saved", async () => {
    const { client, open } = await mount({ "a.txt": "x" });
    await open("a.txt");
    type("1");
    const release = client.hold("write:a.txt");
    pressSave();
    pressSave();
    await settle();
    release();
    await settle();
    expect(client.writeCalls).toHaveLength(1);
  });

  it("closes a tab with no unsaved changes at once, and shows its neighbour", async () => {
    const { open } = await mount({ "a.txt": "A", "b.txt": "B", "c.txt": "C" });
    await open("a.txt");
    await open("b.txt");
    await open("c.txt");
    fireEvent.click(screen.getByRole("button", { name: "Close b.txt" }));
    expect(tabs().map((t) => t.textContent)).toEqual(["a.txt", "c.txt"]);
    expect(text()).toBe("C");
    fireEvent.click(screen.getByRole("button", { name: "Close c.txt" }));
    await settle();
    expect(text()).toBe("A");
    fireEvent.click(screen.getByRole("button", { name: "Close a.txt" }));
    await settle();
    expect(tabs()).toHaveLength(0);
    expect(screen.getByText(/open a file/i)).toBeTruthy();
  });

  it("asks before closing a tab with unsaved changes, and closes it only when told to discard them", async () => {
    const { client, open } = await mount({ "a.txt": "A", "b.txt": "B" });
    await open("a.txt");
    type("edited ", 0);
    await open("b.txt");
    fireEvent.click(screen.getByRole("button", { name: "Close a.txt" }));
    const confirm = screen.getByRole("alertdialog");
    expect(confirm.textContent).toMatch(/a\.txt/);
    expect(tabs()).toHaveLength(2);
    fireEvent.click(within(confirm).getByRole("button", { name: /keep editing/i }));
    expect(screen.queryByRole("alertdialog")).toBeNull();
    expect(tabs()).toHaveLength(2);

    fireEvent.click(screen.getByRole("button", { name: "Close a.txt" }));
    fireEvent.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: /discard changes/i }));
    expect(tabs().map((t) => t.textContent)).toEqual(["b.txt"]);
    expect(client.textOf("a.txt")).toBe("A");
  });

  it("closes a tab with the middle button too", async () => {
    const { open } = await mount({ "a.txt": "A", "b.txt": "B" });
    await open("a.txt");
    await open("b.txt");
    fireEvent(tab("a.txt"), new MouseEvent("auxclick", { bubbles: true, button: 1 }));
    expect(tabs().map((t) => t.textContent)).toEqual(["b.txt"]);
  });

  it("moves between tabs with the arrow keys", async () => {
    const { open } = await mount({ "a.txt": "A", "b.txt": "B", "c.txt": "C" });
    await open("a.txt");
    await open("b.txt");
    await open("c.txt");
    const list = screen.getByRole("tablist");
    fireEvent.keyDown(list, { key: "ArrowLeft" });
    await settle();
    expect(tab("b.txt").getAttribute("aria-selected")).toBe("true");
    fireEvent.keyDown(list, { key: "Home" });
    await settle();
    expect(tab("a.txt").getAttribute("aria-selected")).toBe("true");
    fireEvent.keyDown(list, { key: "ArrowLeft" });
    await settle();
    expect(tab("c.txt").getAttribute("aria-selected")).toBe("true");
    fireEvent.keyDown(list, { key: "End" });
    await settle();
    expect(tab("c.txt").getAttribute("aria-selected")).toBe("true");
  });

  it("scrolls the tab strip to the tab that is shown, so a new tab is never off screen", async () => {
    const scrolled: Element[] = [];
    const original = Element.prototype.scrollIntoView;
    Element.prototype.scrollIntoView = function (this: Element) {
      scrolled.push(this);
    };
    try {
      const { open } = await mount({ "a.txt": "A", "b.txt": "B" });
      await open("a.txt");
      await open("b.txt");
      // the whole tab, its close button included: scrolling only the button leaves the close button out of view
      expect(scrolled.at(-1)).toBe(tab("b.txt").parentElement);
      expect(scrolled.at(-1)?.contains(screen.getByRole("button", { name: "Close b.txt" }))).toBe(true);
      fireEvent.click(tab("a.txt"));
      await settle();
      expect(scrolled.at(-1)).toBe(tab("a.txt").parentElement);
    } finally {
      Element.prototype.scrollIntoView = original;
    }
  });

  it("shows why a file could not be opened, in its tab, with no editor, and tries again on request", async () => {
    const { client, open } = await mount({ "pic.png": "data" });
    client.failNext("read:pic.png", new FsError("notText", "\"pic.png\" is not valid UTF-8 text"));
    await open("pic.png");
    expect(screen.getByRole("alert").textContent).toMatch(/not valid UTF-8/);
    expect(tabs()).toHaveLength(1);
    expect(document.querySelector(".ed-host")?.classList.contains("ed-hidden")).toBe(true);
    fireEvent.click(within(screen.getByRole("alert")).getByRole("button", { name: /try again/i }));
    await settle();
    expect(screen.queryByRole("alert")).toBeNull();
    expect(text()).toBe("data");
  });

  it("tells the owner which file is shown and whether anything is unsaved", async () => {
    const { open, props } = await mount({ "a.txt": "A", "b.txt": "B" });
    await open("a.txt");
    expect(props.onActiveChange).toHaveBeenLastCalledWith("a.txt");
    expect(props.onDirtyChange).not.toHaveBeenCalledWith(true);
    type("x");
    expect(props.onDirtyChange).toHaveBeenLastCalledWith(true);
    await open("b.txt");
    expect(props.onActiveChange).toHaveBeenLastCalledWith("b.txt");
    expect(props.onDirtyChange).toHaveBeenLastCalledWith(true);
    fireEvent.click(screen.getByRole("button", { name: "Close b.txt" }));
    await settle();
    fireEvent.click(screen.getByRole("button", { name: "Close a.txt" }));
    fireEvent.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: /discard/i }));
    await settle();
    expect(props.onActiveChange).toHaveBeenLastCalledWith(null);
    expect(props.onDirtyChange).toHaveBeenLastCalledWith(false);
  });

  it("drops every tab when the folder changes, and ignores a file that arrives for the old one", async () => {
    const client = new FakeFsClient({ "a.txt": "A" });
    const release = client.hold("read:a.txt");
    const view = render(<Editor root="C:/old" client={client} openRequest={null} />);
    view.rerender(<Editor root="C:/old" client={client} openRequest={request("a.txt")} />);
    await settle();
    view.rerender(<Editor root="C:/new" client={client} openRequest={null} />);
    await settle();
    release();
    await settle();
    expect(tabs()).toHaveLength(0);
    expect(screen.getByText(/open a file/i)).toBeTruthy();
    expect(text()).toBe("");
  });

  it("does not fill a tab in the new folder with a read that was started for the old one", async () => {
    const client = new FakeFsClient({ "a.txt": "OLD" });
    const release = client.holdNext("read:a.txt");
    const view = render(<Editor root="C:/old" client={client} openRequest={null} />);
    view.rerender(<Editor root="C:/old" client={client} openRequest={request("a.txt")} />);
    await settle();
    // The folder changes and the same path is opened in the new one, whose file says something else.
    view.rerender(<Editor root="C:/new" client={client} openRequest={null} />);
    await settle();
    client.put("a.txt", "NEW");
    view.rerender(<Editor root="C:/new" client={client} openRequest={request("a.txt")} />);
    await settle();
    expect(text()).toBe("NEW");
    release();
    await settle();
    expect(text()).toBe("NEW");
    expect(tabs()).toHaveLength(1);
  });

  it("does not mark a tab in the new folder failed because of a read that failed for the old one", async () => {
    const client = new FakeFsClient({ "a.txt": "OLD" });
    const release = client.holdNext("read:a.txt");
    const view = render(<Editor root="C:/old" client={client} openRequest={null} />);
    view.rerender(<Editor root="C:/old" client={client} openRequest={request("a.txt")} />);
    await settle();
    view.rerender(<Editor root="C:/new" client={client} openRequest={null} />);
    await settle();
    client.put("a.txt", "NEW");
    view.rerender(<Editor root="C:/new" client={client} openRequest={request("a.txt")} />);
    await settle();
    // Only now does the old folder's read fail: the one still waiting is the next to reach the failure.
    client.failNext("read:a.txt", new FsError("io", "the old folder's disk went away"));
    release();
    await settle();
    expect(screen.queryByRole("alert")).toBeNull();
    expect(text()).toBe("NEW");
  });

  async function conflictThenChangeFolder() {
    const client = new FakeFsClient({ "a.txt": "original" });
    const view = render(<Editor root="C:/old" client={client} openRequest={null} />);
    view.rerender(<Editor root="C:/old" client={client} openRequest={request("a.txt")} />);
    await settle();
    type("mine ", 0);
    client.changeBehindBack("a.txt", "theirs of the old folder");
    pressSave();
    await settle();
    const release = client.holdNext("read:a.txt");
    fireEvent.click(screen.getByRole("button", { name: /reload from disk/i }));
    await settle();
    view.rerender(<Editor root="C:/new" client={client} openRequest={null} />);
    await settle();
    client.put("a.txt", "NEW");
    view.rerender(<Editor root="C:/new" client={client} openRequest={request("a.txt")} />);
    await settle();
    return { client, release };
  }

  it("does not replace a tab in the new folder with a reload that was started for the old one", async () => {
    const { release } = await conflictThenChangeFolder();
    expect(text()).toBe("NEW");
    release();
    await settle();
    expect(text()).toBe("NEW");
  });

  it("does not show a failed reload from the old folder in the new one", async () => {
    const { client, release } = await conflictThenChangeFolder();
    client.failNext("read:a.txt", new FsError("io", "the old folder's reload failed"));
    release();
    await settle();
    expect(screen.queryByRole("alert")).toBeNull();
    expect(text()).toBe("NEW");
  });

  it("does not show a failed save from the old folder in the new one", async () => {
    const client = new FakeFsClient({ "a.txt": "A" });
    const view = render(<Editor root="C:/old" client={client} openRequest={null} />);
    view.rerender(<Editor root="C:/old" client={client} openRequest={request("a.txt")} />);
    await settle();
    type("x");
    client.failNext("write:a.txt", new FsError("io", "the old folder's disk is full"));
    const release = client.holdNext("write:a.txt");
    pressSave();
    await settle();
    view.rerender(<Editor root="C:/new" client={client} openRequest={null} />);
    await settle();
    view.rerender(<Editor root="C:/new" client={client} openRequest={request("a.txt")} />);
    await settle();
    release();
    await settle();
    expect(screen.queryByRole("alert")).toBeNull();
    expect(screen.queryByText(/disk is full/)).toBeNull();
  });

  it("does not take the old folder's saved version for the new folder's file", async () => {
    const client = new FakeFsClient({ "a.txt": "A" });
    const view = render(<Editor root="C:/old" client={client} openRequest={null} />);
    view.rerender(<Editor root="C:/old" client={client} openRequest={request("a.txt")} />);
    await settle();
    type("x");
    const release = client.holdNext("write:a.txt");
    pressSave();
    await settle();
    view.rerender(<Editor root="C:/new" client={client} openRequest={null} />);
    await settle();
    view.rerender(<Editor root="C:/new" client={client} openRequest={request("a.txt")} />);
    await settle();
    const versionRead = (await client.read("C:/new", "a.txt")).version;
    type("y");
    release();
    await settle();
    // The old folder's save finishes, and changes what is on disk; what the new tab saves against is still what it read.
    pressSave();
    await settle();
    expect(client.writeCalls.at(-1)?.expectedVersion).toBe(versionRead);
  });

  it("uses the folder it was given for every call", async () => {
    const { client, open } = await mount({ "a.txt": "A" }, "D:/other");
    await open("a.txt");
    type("x");
    pressSave();
    await settle();
    expect(client.readCalls[0].root).toBe("D:/other");
    expect(client.writeCalls[0].root).toBe("D:/other");
  });

  describe("files that change under the editor, and Save all", () => {
    const comeBack = () => act(async () => { window.dispatchEvent(new Event("focus")); await new Promise<void>((resolve) => setTimeout(resolve, 0)); });

    it("replaces the text of a file with no edits when it changed on disk, and says so", async () => {
      const { client, open } = await mount({ "a.txt": "before" });
      await open("a.txt");
      client.changeBehindBack("a.txt", "after, by an agent");
      await comeBack();
      expect(text()).toBe("after, by an agent");
      expect(screen.getByRole("status", { name: "" }).textContent).toContain("changed on disk and was reloaded");
      expect(within(tab("a.txt")).queryByLabelText(/unsaved/i)).toBeNull();
    });

    it("never replaces a file that has edits: it marks it changed and keeps the edits", async () => {
      const { client, open } = await mount({ "a.txt": "before" });
      await open("a.txt");
      type("mine ", 0);
      client.changeBehindBack("a.txt", "theirs");
      await comeBack();
      expect(text()).toBe("mine before");
      expect(screen.getByRole("alert").textContent).toContain("changed on disk while it has unsaved edits");
      expect(within(screen.getByRole("alert")).getByRole("button", { name: /reload from disk/i })).toBeTruthy();
    });

    it("saves every file with unsaved text, the one in front and the ones behind it", async () => {
      const { client, open } = await mount({ "a.txt": "a", "b.txt": "b" });
      await open("a.txt");
      type("1", 0);
      await open("b.txt");
      type("2", 0);
      expect(tabs().filter((t) => t.querySelector(".ed-dot"))).toHaveLength(2);
      fireEvent.click(screen.getByRole("button", { name: "Save all" }));
      await settle();
      expect(client.textOf("a.txt")).toBe("1a");
      expect(client.textOf("b.txt")).toBe("2b");
      expect(tabs().filter((t) => t.querySelector(".ed-dot"))).toHaveLength(0);
      expect((screen.getByRole("button", { name: "Save all" }) as HTMLButtonElement).disabled).toBe(true);
    });
  });
});

describe("viewers", () => {
  it("previews Markdown and HTML in a frame with every sandbox allowance off, and goes back to the text", async () => {
    const h = await mount({ "README.md": "# Hello\n\nbody", "page.html": "<h1>Hi</h1><script>window.top.x=1</script>", "a.ts": "let a" });
    await h.open("README.md");
    fireEvent.click(screen.getByRole("button", { name: "Preview" }));
    const frame = screen.getByTitle("Preview of README.md") as HTMLIFrameElement;
    expect(frame.getAttribute("sandbox"), "an empty list: no script, form, popup or same-origin").toBe("");
    expect(frame.getAttribute("srcdoc")).toContain("<h1>Hello</h1>");
    expect(frame.getAttribute("srcdoc")).toContain("default-src 'none'");
    fireEvent.click(screen.getByRole("button", { name: "Edit" }));
    expect(screen.queryByTitle("Preview of README.md")).toBeNull();
    await h.open("page.html");
    fireEvent.click(screen.getByRole("button", { name: "Preview" }));
    expect((screen.getByTitle("Preview of page.html") as HTMLIFrameElement).getAttribute("sandbox")).toBe("");
    await h.open("a.ts");
    expect(screen.queryByRole("button", { name: "Preview" }), "code has no preview button").toBeNull();
  });

  it("shows a picture file as a picture instead of a failed text open", async () => {
    const h = await mount({ "logo.png": "binary" });
    h.client.read = async () => { throw new FsError("notText", "\"logo.png\" has NUL bytes, so it is not text"); };
    (h.client as { readImage?: unknown }).readImage = async () => ({ mime: "image/png", dataUrl: "data:image/png;base64,AAAA", size: 4 });
    await h.open("logo.png");
    await settle();
    const image = screen.getByRole("img", { name: "logo.png" }) as HTMLImageElement;
    expect(image.getAttribute("src")).toBe("data:image/png;base64,AAAA");
    expect(screen.queryByRole("button", { name: "Try again" })).toBeNull();
  });
});

describe("tables and PDFs", () => {
  it("previews a CSV file as a read-only table with its first row as the header", async () => {
    const h = await mount({ "people.csv": 'name,note\nAda,"first, programmer"\n' });
    await h.open("people.csv");
    fireEvent.click(screen.getByRole("button", { name: "Preview" }));
    const table = screen.getByRole("table");
    expect(within(table).getAllByRole("columnheader").map((cell) => cell.textContent)).toEqual(["name", "note"]);
    expect(within(table).getAllByRole("cell").map((cell) => cell.textContent)).toEqual(["Ada", "first, programmer"]);
  });

  it("opens a PDF in the PDF viewer from a local blob, without reading it as text", async () => {
    const h = await mount({ "doc.pdf": "%PDF-1.4" });
    const read = vi.spyOn(h.client, "read");
    (h.client as { readPdf?: unknown }).readPdf = async () => ({ base64: "JVBERi0xLjQK", size: 9 });
    const made: Blob[] = [];
    Object.assign(URL, { createObjectURL: (blob: Blob) => { made.push(blob); return "blob:local/1"; }, revokeObjectURL: vi.fn() });
    await h.open("doc.pdf");
    await settle();
    expect((screen.getByTitle("PDF doc.pdf") as HTMLIFrameElement).getAttribute("src")).toBe("blob:local/1");
    expect(made[0].type).toBe("application/pdf");
    expect(read, "a PDF is not read as text").not.toHaveBeenCalled();
  });

  it("opens an Excel file as a table per sheet, with a tab to switch sheets", async () => {
    const h = await mount({ "book.xlsx": "PK" });
    const read = vi.spyOn(h.client, "read");
    (h.client as { readOffice?: unknown }).readOffice = async () => ({
      kind: "sheets",
      sheets: [
        { name: "Sales", rows: [["item", "qty"], ["Widget", "12"], ["Gadget"]], totalRows: 3 },
        { name: "Notes", rows: [["remember"]], totalRows: 1 }
      ]
    });
    await h.open("book.xlsx");
    await settle();
    expect(read, "an Excel file is not read as text").not.toHaveBeenCalled();
    const table = screen.getByRole("table");
    expect(within(table).getAllByRole("columnheader").map((cell) => cell.textContent)).toEqual(["item", "qty"]);
    // a short row is padded to the header's width
    expect(within(table).getAllByRole("cell").map((cell) => cell.textContent)).toEqual(["Widget", "12", "Gadget", ""]);
    fireEvent.click(screen.getByRole("tab", { name: "Notes" }));
    expect(within(screen.getByRole("table")).getAllByRole("columnheader").map((cell) => cell.textContent)).toEqual(["remember"]);
  });

  it("opens a Word file in the frame with no allowances, every word of it escaped", async () => {
    const h = await mount({ "plan.docx": "PK" });
    (h.client as { readOffice?: unknown }).readOffice = async () => ({
      kind: "document",
      truncated: false,
      blocks: [{ kind: "heading", level: 1, text: "Plan" }, { kind: "paragraph", text: "<img src=x onerror=alert(1)> & more" }, { kind: "listItem", text: "one" }, { kind: "table", rows: [["a", "b"]] }]
    });
    await h.open("plan.docx");
    await settle();
    const frame = screen.getByTitle("Document plan.docx") as HTMLIFrameElement;
    expect(frame.getAttribute("sandbox")).toBe("");
    const page = frame.getAttribute("srcdoc") ?? "";
    expect(page).toContain("<h1>Plan</h1>");
    expect(page).toContain("&lt;img src=x onerror=alert(1)&gt; &amp; more");
    expect(page).not.toContain("<img");
    expect(page).toContain("<li>one</li>");
  });
});
