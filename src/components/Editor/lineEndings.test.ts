import { describe, expect, it } from "vitest";
import { detectLineEnding, fromEditorText, toEditorText } from "./lineEndings";

describe("detectLineEnding", () => {
  it("calls text with no line break LF, so a one-line file is saved as it was", () => {
    expect(detectLineEnding("")).toBe("lf");
    expect(detectLineEnding("one line")).toBe("lf");
  });

  it("tells LF, CRLF and a mixture apart", () => {
    expect(detectLineEnding("a\nb\nc\n")).toBe("lf");
    expect(detectLineEnding("a\r\nb\r\nc\r\n")).toBe("crlf");
    expect(detectLineEnding("\r\n")).toBe("crlf");
    expect(detectLineEnding("a\r\nb\nc")).toBe("mixed");
    expect(detectLineEnding("a\nb\r\n")).toBe("mixed");
  });

  it("calls a lone carriage return a mixture, because the editor would read it as a line break and a save would change it", () => {
    expect(detectLineEnding("a\rb")).toBe("mixed");
    expect(detectLineEnding("a\r\nb\rc")).toBe("mixed");
    expect(detectLineEnding("a\r")).toBe("mixed");
  });
});

describe("toEditorText and fromEditorText", () => {
  const samples = ["", "x", "a\nb", "a\nb\n", "\n\n\n", "tab\tand 中ὠ0 text\n"];

  it("leave LF text alone in both directions", () => {
    for (const text of samples) {
      expect(toEditorText(text, "lf")).toBe(text);
      expect(fromEditorText(text, "lf")).toBe(text);
    }
  });

  it("give the editor LF only, and give a CRLF file back with CRLF on every line, so a file opened and saved is unchanged", () => {
    for (const lf of samples) {
      const crlf = lf.replace(/\n/g, "\r\n");
      expect(toEditorText(crlf, "crlf")).toBe(lf);
      expect(fromEditorText(toEditorText(crlf, "crlf"), "crlf")).toBe(crlf);
    }
  });

  it("put CRLF on lines the user added, and only on line breaks", () => {
    expect(fromEditorText("one\ntwo\nthree", "crlf")).toBe("one\r\ntwo\r\nthree");
    expect(fromEditorText("no break", "crlf")).toBe("no break");
  });
});
