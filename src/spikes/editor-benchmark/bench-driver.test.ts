// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { BenchFile, EditorAdapter, LanguageId } from "./adapter";
import { runScenario } from "./bench-driver";

// The driver is the benchmark's instrument: it opens the files, times them, and later checks that the
// editor held what it was given. It is tested here with a stand-in editor that can hold the wrong
// text, because a check that cannot notice a wrong editor would make "every run matched" meaningless.
class FakeAdapter implements EditorAdapter {
  readonly name = "codemirror" as const;
  readonly opened: string[] = [];
  readonly activated: string[] = [];
  private files = new Map<string, string>();
  private active = "";
  constructor(private readonly alter: (file: BenchFile) => string = (file) => file.text) {}
  mount(): void {}
  open(file: BenchFile): void {
    this.opened.push(file.name);
    this.files.set(file.name, this.alter(file));
    this.active = file.name;
  }
  activate(name: string): void {
    this.activated.push(name);
    if (!this.files.has(name)) throw new Error(`No open tab named ${name}`);
    this.active = name;
  }
  tabs(): string[] {
    return [...this.files.keys()];
  }
  text(): string {
    return this.files.get(this.active) ?? "";
  }
  language(): LanguageId {
    return "plaintext";
  }
  insert(): void {}
  moveCursor(): void {}
  cursorOffset(): number {
    return 0;
  }
  undo(): void {}
  dispose(): void {}
}

const files: BenchFile[] = [
  { name: "one.ts", text: "export const one = 1;\n" },
  { name: "two.rs", text: "fn main() {}\n" },
  { name: "three.css", text: "body { margin: 0 }\n" }
];

function serve(response: unknown, ok = true, status = 200) {
  const fetchMock = vi.fn(async () => ({ ok, status, json: async () => response }));
  vi.stubGlobal("fetch", fetchMock);
  return fetchMock;
}

beforeEach(() => {
  delete window.__bench;
  delete window.__verify;
  window.history.replaceState({}, "", "/");
});
afterEach(() => vi.unstubAllGlobals());

describe("the benchmark driver", () => {
  it("opens every file in the order served and publishes what it did", async () => {
    const fetchMock = serve(files);
    const adapter = new FakeAdapter();
    await runScenario(adapter, document.createElement("div"));
    expect(fetchMock).toHaveBeenCalledWith("/scenario/idle");
    expect(adapter.opened).toEqual(["one.ts", "two.rs", "three.css"]);
    const outcome = window.__bench;
    expect(outcome).toMatchObject({ done: true, editor: "codemirror", scenario: "idle", error: null });
    expect(outcome?.files).toEqual(files.map((f) => ({ name: f.name, bytes: new Blob([f.text]).size })));
    expect(outcome?.openMs).toHaveLength(3);
    expect(outcome?.readyMs).toBeGreaterThan(0);
  });

  it("counts a file's size in bytes, not characters", async () => {
    serve([{ name: "accents.txt", text: "héllo €" }]);
    await runScenario(new FakeAdapter(), document.createElement("div"));
    // 7 characters, but 10 bytes: the e with an accent takes 2 and the euro sign takes 3.
    expect(window.__bench?.files).toEqual([{ name: "accents.txt", bytes: new TextEncoder().encode("héllo €").length }]);
    expect(window.__bench?.files[0].bytes).toBeGreaterThan("héllo €".length);
  });

  it("asks for the scenario named in the page address", async () => {
    window.history.replaceState({}, "", "/?scenario=large-log");
    const fetchMock = serve(files.slice(0, 1));
    await runScenario(new FakeAdapter(), document.createElement("div"));
    expect(fetchMock).toHaveBeenCalledWith("/scenario/large-log");
    expect(window.__bench?.scenario).toBe("large-log");
  });

  it("reports an error, and no verification, when the files cannot be fetched", async () => {
    serve(null, false, 404);
    await runScenario(new FakeAdapter(), document.createElement("div"));
    expect(window.__bench?.done).toBe(true);
    expect(window.__bench?.error).toContain("404");
    expect(window.__verify).toBeUndefined();
  });

  it("reports an error when the editor throws while opening a file", async () => {
    serve(files);
    const adapter = new FakeAdapter();
    adapter.open = () => {
      throw new Error("editor exploded");
    };
    await runScenario(adapter, document.createElement("div"));
    expect(window.__bench?.error).toBe("editor exploded");
  });

  describe("verification", () => {
    it("shows each file again and finds every one equal when the editor held what it was given", async () => {
      serve(files);
      const adapter = new FakeAdapter();
      await runScenario(adapter, document.createElement("div"));
      adapter.activated.length = 0;
      const rows = window.__verify?.() ?? [];
      expect(adapter.activated).toEqual(["one.ts", "two.rs", "three.css"]);
      expect(rows.map((r) => r.name)).toEqual(["one.ts", "two.rs", "three.css"]);
      expect(rows.every((r) => r.equal)).toBe(true);
      expect(rows.map((r) => r.actualChars)).toEqual(files.map((f) => f.text.length));
    });

    it("finds the file the editor held only part of, and only that file", async () => {
      serve(files);
      await runScenario(new FakeAdapter((f) => (f.name === "two.rs" ? f.text.slice(0, 4) : f.text)), document.createElement("div"));
      const rows = window.__verify?.() ?? [];
      expect(rows.map((r) => [r.name, r.equal])).toEqual([
        ["one.ts", true],
        ["two.rs", false],
        ["three.css", true]
      ]);
      expect(rows[1]).toMatchObject({ expectedChars: files[1].text.length, actualChars: 4 });
    });

    it("finds text that is the same length but not the same", async () => {
      serve(files);
      await runScenario(new FakeAdapter((f) => f.text.replace(/./, "#")), document.createElement("div"));
      expect((window.__verify?.() ?? []).every((r) => !r.equal)).toBe(true);
    });

    it("does not count a different line ending as a difference, but does count a different character", async () => {
      serve([{ name: "crlf.txt", text: "a\r\nb\r\nc" }]);
      await runScenario(new FakeAdapter((f) => f.text.replace(/\r\n/g, "\n")), document.createElement("div"));
      expect(window.__verify?.()[0]).toMatchObject({ equal: true, expectedChars: 5, actualChars: 5 });
      serve([{ name: "crlf.txt", text: "a\r\nb\r\nc" }]);
      await runScenario(new FakeAdapter((f) => f.text.replace(/\r\n/g, " ")), document.createElement("div"));
      expect(window.__verify?.()[0].equal).toBe(false);
    });
  });
});
