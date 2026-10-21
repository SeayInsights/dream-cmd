import { describe, expect, it } from "vitest";
import { languageFor } from "./adapter";

describe("languageFor", () => {
  it("maps each extension the benchmark opens to its language", () => {
    expect(languageFor("App.tsx")).toBe("typescript");
    expect(languageFor("main.ts")).toBe("typescript");
    expect(languageFor("run.js")).toBe("javascript");
    expect(languageFor("view.jsx")).toBe("javascript");
    expect(languageFor("serve.mjs")).toBe("javascript");
    expect(languageFor("data_bridge.rs")).toBe("rust");
    expect(languageFor("styles.css")).toBe("css");
    expect(languageFor("README.md")).toBe("markdown");
  });

  it("ignores the case of the extension", () => {
    expect(languageFor("APP.TSX")).toBe("typescript");
    expect(languageFor("Notes.MD")).toBe("markdown");
  });

  it("treats anything else, and a name with no extension, as plain text", () => {
    expect(languageFor("audit-results.json")).toBe("plaintext");
    expect(languageFor("output.log")).toBe("plaintext");
    expect(languageFor("Makefile")).toBe("plaintext");
    expect(languageFor("archive.tar.gz")).toBe("plaintext");
    expect(languageFor("")).toBe("plaintext");
  });

  it("looks at the last extension only", () => {
    expect(languageFor("styles.css.map")).toBe("plaintext");
    expect(languageFor("component.test.tsx")).toBe("typescript");
  });
});
