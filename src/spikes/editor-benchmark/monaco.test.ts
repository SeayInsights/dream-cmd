// @vitest-environment jsdom
import { describe, expect, it } from "vitest";
import * as monaco from "monaco-editor";
import { runAdapterContract } from "./contract";
import { MonacoAdapter } from "./monaco-adapter";

// Monaco asks the window for display facts that jsdom does not implement. These stand-ins answer
// "no" and "nothing", so Monaco starts; they do not fake any editing behaviour the tests rely on.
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

runAdapterContract("Monaco", () => new MonacoAdapter());

// Disposing Monaco's models also empties the page, so the contract's page check cannot see an
// editor that was never disposed. Monaco keeps its own registry of live editors and models.
describe("Monaco adapter cleanup", () => {
  it("leaves no editor and no model alive after dispose", () => {
    const host = document.createElement("div");
    document.body.appendChild(host);
    const adapter = new MonacoAdapter();
    adapter.mount(host);
    adapter.open({ name: "a.ts", text: "const a = 1;\n" });
    adapter.open({ name: "b.rs", text: "fn main() {}\n" });
    expect(monaco.editor.getEditors().length).toBe(1);
    expect(monaco.editor.getModels().length).toBe(2);
    adapter.dispose();
    expect(monaco.editor.getEditors().length).toBe(0);
    expect(monaco.editor.getModels().length).toBe(0);
    host.remove();
  });
});
