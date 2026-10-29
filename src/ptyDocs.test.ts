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
    // The names the code uses are read from the body of default_shell (comments off), not from anywhere in the file:
    // a comment elsewhere that names one would otherwise hide a change to the code. `$SHELL` is the variable's name there.
    const start = ptySessionRaw.indexOf("pub fn default_shell() -> String {");
    expect(start).toBeGreaterThanOrEqual(0);
    const end = ptySessionRaw.indexOf("\n}", start);
    const body = ptySessionRaw
      .slice(start, end)
      .split(/\r?\n/)
      .filter((line) => !line.trim().startsWith("//"))
      .join("\n");
    const inCode = ["pwsh.exe", "powershell.exe", 'var("SHELL")', '"/bin/sh"'];
    expect(inCode.filter((literal) => !body.includes(literal))).toEqual([]);
    const { text } = prose(ptyCommandsRaw);
    expect(picks.filter((shell) => !text.includes(shell))).toEqual([]);
  });

  it("have no comment marker typed into a comment's text", () => {
    for (const source of [ptyCommandsRaw, ptySessionRaw]) {
      expect(prose(source).lines.filter((line) => /^\/\/[/!]?(?:\s|$)/.test(line))).toEqual([]);
    }
  });
});
