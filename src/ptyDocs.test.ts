import { describe, expect, it } from "vitest";
import ptyCommandsRaw from "../src-tauri/src/pty/commands.rs?raw";
import ptySessionRaw from "../src-tauri/src/pty/session.rs?raw";

// The comment text of a Rust source with the `//`, `///` and `//!` markers taken off and each paragraph joined into
// one line, so a phrase wrapped over two lines is still found. A marker left inside the text stays in it.
function prose(source: string): { text: string; lines: string[] } {
  const lines = source
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter((line) => line.startsWith("//"))
    .map((line) => line.replace(/^\/\/[/!]?\s?/, ""));
  return { text: lines.join(" ").replace(/\s+/g, " "), lines };
}

describe("the terminal's doc comments", () => {
  it("never say 'the default shell' or 'the user's shell' in place of which shell is started", () => {
    for (const source of [ptyCommandsRaw, ptySessionRaw]) {
      expect(prose(source).text).not.toMatch(/the (?:default|user's) shell/i);
    }
  });

  it("name every shell default_shell can pick", () => {
    // Windows: pwsh.exe if it is on the PATH, else powershell.exe; elsewhere: $SHELL, else /bin/sh.
    const picks = ["pwsh.exe", "powershell.exe", "$SHELL", "/bin/sh"];
    expect(picks.filter((shell) => !ptySessionRaw.includes(shell))).toEqual([]);
    const { text } = prose(ptyCommandsRaw);
    expect(picks.filter((shell) => !text.includes(shell))).toEqual([]);
  });

  it("have no comment marker typed into a comment's text", () => {
    for (const source of [ptyCommandsRaw, ptySessionRaw]) {
      expect(prose(source).lines.filter((line) => /^\/\/[/!]?(?:\s|$)/.test(line))).toEqual([]);
    }
  });
});
