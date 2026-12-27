// @vitest-environment jsdom
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { EditorView } from "@codemirror/view";
import { afterEach, describe, expect, it, vi } from "vitest";
import { FakeFsClient } from "../../fs/fakeFs";
import { FsError } from "../../fs/fsClient";
import { FilesPanel } from "./FilesPanel";

afterEach(() => { cleanup(); vi.unstubAllGlobals(); });

function stubLayoutStorage() {
  const values = new Map<string, string>();
  vi.stubGlobal("localStorage", {
    getItem: (key: string) => values.get(key) ?? null,
    setItem: (key: string, value: string) => { values.set(key, value); },
    removeItem: (key: string) => { values.delete(key); }
  });
}

const settle = () => act(async () => void (await new Promise<void>((resolve) => setTimeout(resolve, 0))));

const live = () => EditorView.findFromDOM(document.querySelector(".cm-editor") as HTMLElement) as EditorView;
const typeInEditor = (insert: string) =>
  act(() => {
    live().dispatch({ changes: { from: 0, insert } });
  });
const treeItem = (name: string) => screen.queryAllByRole("treeitem").find((el) => el.getAttribute("data-name") === name) as HTMLElement;
const folderInput = () => screen.getByRole("textbox", { name: /folder/i }) as HTMLInputElement;
const openFolder = (path: string) => {
  fireEvent.change(folderInput(), { target: { value: path } });
  fireEvent.click(screen.getByRole("button", { name: /^open$/i }));
};

const files = () => new FakeFsClient({ "README.md": "# one\n", "src/main.ts": "let a = 1;\n" });

describe("FilesPanel", () => {
  it("opens the folder chosen in the Browse dialog, and offers a folder opened before as a recent one", async () => {
    stubLayoutStorage();
    const pick = vi.fn().mockResolvedValue("C:/picked");
    const first = render(<FilesPanel client={files()} pickFolder={pick} />);
    fireEvent.click(screen.getByRole("button", { name: "Browse" }));
    await settle();
    expect(pick).toHaveBeenCalled();
    expect(folderInput().value).toBe("C:/picked");
    expect(treeItem("README.md")).toBeTruthy();
    first.unmount();
    render(<FilesPanel client={files()} />);
    fireEvent.click(within(screen.getByRole("list", { name: "Recent folders" })).getByRole("button", { name: "C:/picked" }));
    await settle();
    expect(treeItem("README.md")).toBeTruthy();
  });

  it("has no Browse button where there is no dialog, and a closed dialog changes nothing", async () => {
    stubLayoutStorage();
    const { unmount } = render(<FilesPanel client={files()} />);
    expect(screen.queryByRole("button", { name: "Browse" })).toBeNull();
    unmount();
    render(<FilesPanel client={files()} initialRoot="C:/work" pickFolder={() => Promise.resolve(null)} />);
    fireEvent.click(screen.getByRole("button", { name: "Browse" }));
    await settle();
    expect(folderInput().value).toBe("C:/work");
  });

  it("keeps unsaved editor text when file navigation is hidden and restored", async () => {
    stubLayoutStorage();
    render(<FilesPanel client={files()} initialRoot="C:/work" />);
    await settle();
    fireEvent.click(treeItem("README.md"));
    await settle();
    typeInEditor("unsaved ");
    fireEvent.click(screen.getByRole("button", { name: "Hide files" }));
    expect(screen.getByRole("button", { name: "Show files" }).getAttribute("aria-expanded")).toBe("false");
    expect(live().state.doc.toString()).toBe("unsaved # one\n");
    fireEvent.click(screen.getByRole("button", { name: "Show files" }));
    expect(treeItem("README.md")).toBeTruthy();
    expect(live().state.doc.toString()).toBe("unsaved # one\n");
  });

  it("resizes file navigation with the keyboard and restores its saved width", async () => {
    stubLayoutStorage();
    render(<FilesPanel client={files()} initialRoot="C:/work" />);
    await settle();
    const separator = screen.getByRole("separator", { name: "Resize file navigation" });
    fireEvent.keyDown(separator, { key: "ArrowRight" });
    expect(separator.getAttribute("aria-valuenow")).toBe("280");
    cleanup();
    render(<FilesPanel client={files()} initialRoot="C:/work" />);
    expect(screen.getByRole("separator", { name: "Resize file navigation" }).getAttribute("aria-valuenow")).toBe("280");
  });

  it("resizes file navigation by dragging the separator", async () => {
    stubLayoutStorage();
    render(<FilesPanel client={files()} initialRoot="C:/work" />);
    await settle();
    const separator = screen.getByRole("separator", { name: "Resize file navigation" });
    fireEvent.pointerDown(separator, { button: 0, pointerId: 1, clientX: 100 });
    fireEvent.pointerMove(separator, { pointerId: 1, clientX: 140 });
    fireEvent.pointerUp(separator, { pointerId: 1, clientX: 140 });
    expect(separator.getAttribute("aria-valuenow")).toBe("300");
  });

  it("asks for a folder when none is open, and shows nothing of the tree or editor until one is", async () => {
    render(<FilesPanel client={files()} />);
    await settle();
    expect(screen.getByText(/enter the path of a folder/i)).toBeTruthy();
    expect(screen.queryByRole("tree")).toBeNull();
    expect(screen.queryByRole("tablist")).toBeNull();
  });

  it("opens the folder it is given at the start", async () => {
    render(<FilesPanel client={files()} initialRoot="C:/work" />);
    await settle();
    expect(treeItem("README.md")).toBeTruthy();
    expect(folderInput().value).toBe("C:/work");
  });

  it("validates a requested project folder before opening it", async () => {
    const client = files();
    const result = vi.fn();
    const view = render(<FilesPanel client={client} initialRoot="C:/one" onRootRequestResult={result} />);
    await settle();
    client.failNext("list:", new FsError("notFound", "registered path is missing"));
    view.rerender(<FilesPanel client={client} initialRoot="C:/one" requestedRoot={{ path: "C:/missing", sequence: 1 }} onRootRequestResult={result} />);
    await waitFor(() => expect(result).toHaveBeenCalledWith(1, false, expect.stringContaining("registered path is missing")));
    expect(folderInput().value).toBe("C:/one");
    view.rerender(<FilesPanel client={client} initialRoot="C:/one" requestedRoot={{ path: "C:/two", sequence: 2 }} onRootRequestResult={result} />);
    await waitFor(() => expect(result).toHaveBeenCalledWith(2, true));
    expect(folderInput().value).toBe("C:/two");
    expect(client.listCalls.some((call) => call.root === "C:/two" && call.dir === "")).toBe(true);
  });

  it("waits for a decision before switching away from unsaved project files", async () => {
    const result = vi.fn();
    const client = files();
    const view = render(<FilesPanel client={client} initialRoot="C:/one" onRootRequestResult={result} />);
    await settle();
    fireEvent.click(treeItem("README.md"));
    await settle();
    typeInEditor("unsaved ");
    view.rerender(<FilesPanel client={client} initialRoot="C:/one" requestedRoot={{ path: "C:/two", sequence: 1 }} onRootRequestResult={result} />);
    await waitFor(() => expect(screen.getByRole("alertdialog", { name: "Unsaved changes" })).toBeTruthy());
    expect(result).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "Keep editing" }));
    expect(result).toHaveBeenCalledWith(1, false);
    expect(folderInput().value).toBe("C:/one");
    view.rerender(<FilesPanel client={client} initialRoot="C:/one" requestedRoot={{ path: "C:/three", sequence: 2 }} onRootRequestResult={result} />);
    await waitFor(() => expect(screen.getByRole("alertdialog", { name: "Unsaved changes" })).toBeTruthy());
    fireEvent.click(screen.getByRole("button", { name: "Discard changes" }));
    expect(result).toHaveBeenCalledWith(2, true);
    expect(folderInput().value).toBe("C:/three");
  });

  it("replaces an old unsaved-change decision when a project request is superseded", async () => {
    const result = vi.fn();
    const client = files();
    const view = render(<FilesPanel client={client} initialRoot="C:/one" onRootRequestResult={result} />);
    await settle();
    fireEvent.click(treeItem("README.md"));
    await settle();
    typeInEditor("unsaved ");
    view.rerender(<FilesPanel client={client} initialRoot="C:/one" requestedRoot={{ path: "C:/two", sequence: 1 }} onRootRequestResult={result} />);
    await waitFor(() => expect(screen.getByRole("alertdialog", { name: "Unsaved changes" }).textContent).toContain("C:/two"));
    view.rerender(<FilesPanel client={client} initialRoot="C:/one" requestedRoot={{ path: "C:/three", sequence: 2 }} onRootRequestResult={result} />);
    await waitFor(() => expect(screen.getByRole("alertdialog", { name: "Unsaved changes" }).textContent).toContain("C:/three"));
    fireEvent.click(screen.getByRole("button", { name: "Discard changes" }));
    expect(result).toHaveBeenCalledWith(2, true);
    expect(result).not.toHaveBeenCalledWith(1, true);
    expect(folderInput().value).toBe("C:/three");
  });

  it("opens a typed folder, then a file from its tree in the editor, and saves it back", async () => {
    const client = files();
    render(<FilesPanel client={client} />);
    openFolder("  C:/work  ");
    await settle();
    expect(client.listCalls[0].root).toBe("C:/work");

    fireEvent.click(treeItem("src"));
    await settle();
    fireEvent.click(treeItem("main.ts"));
    await settle();
    expect(screen.getByRole("tab", { name: /main\.ts/ })).toBeTruthy();
    expect(treeItem("main.ts").getAttribute("aria-selected")).toBe("true");
    expect(live().state.doc.toString()).toBe("let a = 1;\n");

    typeInEditor("// edited\n");
    fireEvent.click(screen.getByRole("button", { name: /^save$/i }));
    await settle();
    expect(client.textOf("src/main.ts")).toBe("// edited\nlet a = 1;\n");
    expect(client.writeCalls[0].root).toBe("C:/work");
  });

  it("shows the tab again when the same file is chosen again in the tree", async () => {
    render(<FilesPanel client={files()} initialRoot="C:/work" />);
    await settle();
    fireEvent.click(treeItem("README.md"));
    fireEvent.click(treeItem("src"));
    await settle();
    fireEvent.click(treeItem("main.ts"));
    await settle();
    expect(screen.getByRole("tab", { name: /main\.ts/ }).getAttribute("aria-selected")).toBe("true");
    fireEvent.click(treeItem("README.md"));
    await settle();
    expect(screen.getByRole("tab", { name: /README\.md/ }).getAttribute("aria-selected")).toBe("true");
    expect(screen.getAllByRole("tab")).toHaveLength(2);
  });

  it("changes folder at once when nothing is unsaved", async () => {
    const client = files();
    client.put("other.txt", "o");
    render(<FilesPanel client={client} initialRoot="C:/one" />);
    await settle();
    fireEvent.click(treeItem("README.md"));
    await settle();
    openFolder("C:/two");
    await settle();
    expect(client.listCalls.at(-1)?.root).toBe("C:/two");
    expect(screen.queryAllByRole("tab")).toHaveLength(0);
    expect(screen.queryByRole("alertdialog")).toBeNull();
  });

  it("reports the folder that is open, and not one it is still asking about", async () => {
    const onRootChange = vi.fn();
    render(<FilesPanel client={files()} initialRoot="C:/one" onRootChange={onRootChange} />);
    await settle();
    expect(onRootChange).toHaveBeenLastCalledWith("C:/one");
    fireEvent.click(treeItem("README.md"));
    await settle();
    typeInEditor("x");
    openFolder("C:/two");
    expect(onRootChange).toHaveBeenLastCalledWith("C:/one");
    fireEvent.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: /keep editing/i }));
    expect(onRootChange).toHaveBeenLastCalledWith("C:/one");
    openFolder("C:/two");
    fireEvent.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: /discard changes/i }));
    await settle();
    expect(onRootChange).toHaveBeenLastCalledWith("C:/two");
  });

  it("asks before changing folder while a file has unsaved changes, and keeps everything if told to keep editing", async () => {
    const client = files();
    render(<FilesPanel client={client} initialRoot="C:/one" />);
    await settle();
    fireEvent.click(treeItem("README.md"));
    await settle();
    typeInEditor("x");
    const calls = client.listCalls.length;
    openFolder("C:/two");
    const confirm = screen.getByRole("alertdialog");
    expect(confirm.textContent).toMatch(/unsaved/i);
    expect(client.listCalls).toHaveLength(calls);
    fireEvent.click(within(confirm).getByRole("button", { name: /keep editing/i }));
    expect(screen.queryByRole("alertdialog")).toBeNull();
    expect(folderInput().value).toBe("C:/one");
    expect(live().state.doc.toString()).toBe("x# one\n");
  });

  it("changes folder and drops the unsaved changes when told to discard them", async () => {
    const client = files();
    render(<FilesPanel client={client} initialRoot="C:/one" />);
    await settle();
    fireEvent.click(treeItem("README.md"));
    await settle();
    typeInEditor("x");
    openFolder("C:/two");
    fireEvent.click(within(screen.getByRole("alertdialog")).getByRole("button", { name: /discard changes/i }));
    await settle();
    expect(client.listCalls.at(-1)?.root).toBe("C:/two");
    expect(screen.queryAllByRole("tab")).toHaveLength(0);
    expect(client.textOf("README.md")).toBe("# one\n");
  });

  it("shows why a folder could not be opened", async () => {
    const client = files();
    client.failNext("list:", new FsError("notADirectory", "the folder does not exist"));
    render(<FilesPanel client={client} />);
    openFolder("C:/nowhere");
    await settle();
    expect(screen.getByRole("alert").textContent).toMatch(/the folder does not exist/);
  });

  it("does not open an empty path", async () => {
    const client = files();
    render(<FilesPanel client={client} />);
    openFolder("   ");
    await settle();
    expect(client.listCalls).toHaveLength(0);
    expect(screen.getByText(/enter the path of a folder/i)).toBeTruthy();
  });
});
