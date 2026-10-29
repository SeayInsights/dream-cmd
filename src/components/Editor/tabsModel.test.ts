import { describe, expect, it } from "vitest";
import type { FsFile } from "../../fs/fsClient";
import { initialTabs, tabsReducer, type TabsAction, type TabsState } from "./tabsModel";

const file = (text: string, over: Partial<FsFile> = {}): FsFile => ({ text, bom: false, size: text.length, version: "v1", ...over });
const run = (actions: TabsAction[], from: TabsState = initialTabs): TabsState => actions.reduce(tabsReducer, from);
const paths = (s: TabsState) => s.tabs.map((t) => t.path);

describe("tabsReducer", () => {
  it("opens a file in a new tab that is loading, and makes it the active one", () => {
    const s = run([{ type: "open", path: "src/a.ts" }]);
    expect(paths(s)).toEqual(["src/a.ts"]);
    expect(s.active).toBe("src/a.ts");
    expect(s.tabs[0]).toMatchObject({ name: "a.ts", status: "loading", dirty: false });
  });

  it("opens a file that is already open by switching to it, never twice", () => {
    const s = run([{ type: "open", path: "a.ts" }, { type: "open", path: "b.ts" }, { type: "open", path: "a.ts" }]);
    expect(paths(s)).toEqual(["a.ts", "b.ts"]);
    expect(s.active).toBe("a.ts");
  });

  it("fills a tab from what was read: normalised text, the mark, the version and the line ending", () => {
    const s = run([{ type: "open", path: "a.txt" }, { type: "loaded", path: "a.txt", file: file("one\r\ntwo\r\n", { bom: true, version: "v7" }) }]);
    expect(s.tabs[0]).toMatchObject({ status: "ready", text: "one\ntwo\n", ending: "crlf", bom: true, version: "v7", dirty: false, readOnlyReason: null });
    expect(s.tabs[0].selection).toEqual({ anchor: 0, head: 0 });
  });

  it("opens a file with mixed line endings read-only, with the reason", () => {
    const s = run([{ type: "open", path: "a.txt" }, { type: "loaded", path: "a.txt", file: file("one\r\ntwo\nthree") }]);
    expect(s.tabs[0].readOnlyReason).toMatch(/line endings/i);
    expect(s.tabs[0].text).toBe("one\r\ntwo\nthree");
  });

  it("keeps a failed read in its tab with the reason", () => {
    const s = run([{ type: "open", path: "a.png" }, { type: "failed", path: "a.png", message: "\"a.png\" is not valid UTF-8 text" }]);
    expect(s.tabs[0]).toMatchObject({ status: "failed", error: "\"a.png\" is not valid UTF-8 text" });
  });

  it("ignores an answer for a tab that has been closed", () => {
    const s = run([{ type: "open", path: "a.ts" }, { type: "close", path: "a.ts" }, { type: "loaded", path: "a.ts", file: file("x") }, { type: "failed", path: "a.ts", message: "m" }]);
    expect(s.tabs).toEqual([]);
    expect(s.active).toBeNull();
  });

  it("keeps only text and the cursor for a tab that is not shown", () => {
    const s = run([
      { type: "open", path: "a.ts" },
      { type: "loaded", path: "a.ts", file: file("hello") },
      { type: "snapshot", path: "a.ts", text: "hello world", selection: { anchor: 3, head: 7 } }
    ]);
    expect(s.tabs[0].text).toBe("hello world");
    expect(s.tabs[0].selection).toEqual({ anchor: 3, head: 7 });
    // Plain data only: no editor state, no view, no function.
    for (const value of Object.values(s.tabs[0])) {
      expect(typeof value).not.toBe("function");
      if (typeof value === "object" && value !== null) expect(Object.getPrototypeOf(value)).toBe(Object.prototype);
    }
  });

  it("marks a tab edited, and clean again once it is saved", () => {
    let s = run([{ type: "open", path: "a.ts" }, { type: "loaded", path: "a.ts", file: file("x") }, { type: "edited", path: "a.ts" }]);
    expect(s.tabs[0].dirty).toBe(true);
    s = run([{ type: "saving", path: "a.ts" }], s);
    expect(s.tabs[0].saving).toBe(true);
    s = run([{ type: "saved", path: "a.ts", version: "v2", stillDirty: false }], s);
    expect(s.tabs[0]).toMatchObject({ dirty: false, saving: false, version: "v2", problem: null });
  });

  it("stays dirty when the text changed while the save was under way", () => {
    let s = run([{ type: "open", path: "a.ts" }, { type: "loaded", path: "a.ts", file: file("x") }, { type: "edited", path: "a.ts" }, { type: "saving", path: "a.ts" }]);
    s = run([{ type: "saved", path: "a.ts", version: "v2", stillDirty: true }], s);
    expect(s.tabs[0]).toMatchObject({ dirty: true, saving: false, version: "v2" });
  });

  it("keeps the edits and shows the problem when a save fails, as a conflict or as an error", () => {
    let s = run([{ type: "open", path: "a.ts" }, { type: "loaded", path: "a.ts", file: file("x") }, { type: "edited", path: "a.ts" }, { type: "saving", path: "a.ts" }]);
    s = run([{ type: "saveFailed", path: "a.ts", kind: "conflict", message: "changed on disk" }], s);
    expect(s.tabs[0]).toMatchObject({ dirty: true, saving: false, problem: { kind: "conflict", message: "changed on disk" } });
    s = run([{ type: "dismissProblem", path: "a.ts" }], s);
    expect(s.tabs[0].problem).toBeNull();
    s = run([{ type: "saveFailed", path: "a.ts", kind: "error", message: "disk full" }], s);
    expect(s.tabs[0].problem).toEqual({ kind: "error", message: "disk full" });
  });

  it("replaces the text when the file is read again, and starts that tab clean", () => {
    let s = run([{ type: "open", path: "a.ts" }, { type: "loaded", path: "a.ts", file: file("old", { version: "v1" }) }, { type: "edited", path: "a.ts" }]);
    const before = s.tabs[0].generation;
    s = run([{ type: "saveFailed", path: "a.ts", kind: "conflict", message: "m" }, { type: "loaded", path: "a.ts", file: file("new from disk", { version: "v9" }) }], s);
    expect(s.tabs[0]).toMatchObject({ text: "new from disk", version: "v9", dirty: false, problem: null });
    expect(s.tabs[0].generation).toBeGreaterThan(before);
  });

  it("closes a tab and shows its neighbour: the one on its right, else the one on its left", () => {
    const three = run([{ type: "open", path: "a" }, { type: "open", path: "b" }, { type: "open", path: "c" }]);
    expect(run([{ type: "activate", path: "b" }, { type: "close", path: "b" }], three).active).toBe("c");
    expect(run([{ type: "close", path: "c" }], three).active).toBe("b");
    expect(run([{ type: "activate", path: "a" }, { type: "close", path: "a" }], three).active).toBe("b");
    expect(run([{ type: "close", path: "a" }], three).active).toBe("c");
    expect(run([{ type: "close", path: "a" }, { type: "close", path: "b" }, { type: "close", path: "c" }], three).active).toBeNull();
  });

  it("closing a tab that is not shown does not change which is shown", () => {
    const s = run([{ type: "open", path: "a" }, { type: "open", path: "b" }, { type: "close", path: "a" }]);
    expect(s.active).toBe("b");
    expect(paths(s)).toEqual(["b"]);
  });

  it("starts empty again", () => {
    const s = run([{ type: "open", path: "a" }, { type: "reset" }]);
    expect(s).toEqual(initialTabs);
  });

  it("ignores actions for a tab that is not there", () => {
    const s = run([{ type: "open", path: "a" }]);
    const after = run([{ type: "edited", path: "zzz" }, { type: "snapshot", path: "zzz", text: "t", selection: { anchor: 0, head: 0 } }, { type: "saved", path: "zzz", version: "v", stillDirty: false }, { type: "activate", path: "zzz" }], s);
    expect(after).toEqual(s);
  });
});
