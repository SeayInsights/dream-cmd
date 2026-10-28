import { afterEach, beforeEach, describe, expect, it } from "vitest";
import type { EditorAdapter } from "./adapter";

const files = [
  { name: "a.ts", text: "export const a = 1;\n" },
  { name: "b.rs", text: "fn main() {}\n" },
  { name: "c.css", text: "body { margin: 0 }\n" },
  { name: "d.md", text: "# Title\n" },
  { name: "e.log", text: "line one\nline two\n" }
];

// One suite, run against every candidate, so each is held to the same behaviour.
export function runAdapterContract(label: string, create: () => EditorAdapter) {
  describe(`${label} adapter contract`, () => {
    let host: HTMLElement;
    let adapter: EditorAdapter;

    beforeEach(() => {
      host = document.createElement("div");
      document.body.appendChild(host);
      adapter = create();
      adapter.mount(host);
    });

    afterEach(() => {
      adapter.dispose();
      host.remove();
    });

    it("shows the text of the file it opened", () => {
      adapter.open(files[0]);
      expect(adapter.text()).toBe(files[0].text);
      expect(adapter.tabs()).toEqual(["a.ts"]);
    });

    it("keeps one tab per file and switches between them without mixing their text", () => {
      for (const file of files) adapter.open(file);
      expect(adapter.tabs()).toEqual(files.map((f) => f.name));
      for (const file of [...files].reverse()) {
        adapter.activate(file.name);
        expect(adapter.text(), file.name).toBe(file.text);
      }
    });

    it("keeps an edit made in a tab after another tab is shown and this one again", () => {
      adapter.open(files[0]);
      adapter.open(files[1]);
      adapter.activate("a.ts");
      adapter.insert("// edited\n");
      adapter.activate("b.rs");
      expect(adapter.text()).toBe(files[1].text);
      adapter.activate("a.ts");
      expect(adapter.text()).toBe("// edited\n" + files[0].text);
    });

    it("highlights each file as the language its extension names", () => {
      const seen: Record<string, string> = {};
      for (const file of files) {
        adapter.open(file);
        seen[file.name] = adapter.language();
      }
      expect(seen).toEqual({
        "a.ts": "typescript",
        "b.rs": "rust",
        "c.css": "css",
        "d.md": "markdown",
        "e.log": "plaintext"
      });
    });

    it("shows the existing tab when a file that is already open is opened again", () => {
      adapter.open(files[0]);
      adapter.open(files[1]);
      adapter.open(files[0]);
      expect(adapter.tabs()).toEqual(["a.ts", "b.rs"]);
      expect(adapter.text()).toBe(files[0].text);
    });

    it("refuses to show a tab that is not open", () => {
      adapter.open(files[0]);
      expect(() => adapter.activate("missing.ts")).toThrow();
    });

    it("keeps each tab's cursor where it was left when another tab is shown", () => {
      adapter.open(files[0]);
      adapter.moveCursor(7);
      adapter.open(files[1]);
      adapter.moveCursor(3);
      adapter.activate("a.ts");
      expect(adapter.cursorOffset()).toBe(7);
      adapter.activate("b.rs");
      expect(adapter.cursorOffset()).toBe(3);
    });

    it("keeps edits when a file that is already open is opened again", () => {
      adapter.open(files[0]);
      adapter.insert("// edited\n");
      adapter.open(files[0]);
      expect(adapter.tabs()).toEqual(["a.ts"]);
      expect(adapter.text()).toBe("// edited\n" + files[0].text);
    });

    it("takes back the last edit, and only in the tab being shown", () => {
      adapter.open(files[0]);
      adapter.open(files[1]);
      adapter.insert("// two\n");
      adapter.activate("a.ts");
      adapter.insert("// one\n");
      adapter.undo();
      expect(adapter.text()).toBe(files[0].text);
      adapter.activate("b.rs");
      expect(adapter.text()).toBe("// two\n" + files[1].text);
    });

    it("removes everything it added to the page when disposed", () => {
      adapter.open(files[0]);
      expect(host.childElementCount, "the editor is in the page before it is disposed").toBeGreaterThan(0);
      adapter.dispose();
      expect(host.childElementCount).toBe(0);
      expect(adapter.tabs(), "no tab is left open after dispose").toEqual([]);
      adapter = create();
      adapter.mount(host);
    });
  });
}
