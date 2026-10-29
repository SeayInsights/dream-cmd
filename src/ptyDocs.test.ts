import { describe, expect, it } from "vitest";
import ptyCommandsRaw from "../src-tauri/src/pty/commands.rs?raw";
import ptySessionRaw from "../src-tauri/src/pty/session.rs?raw";

describe("the terminal's doc comments", () => {
  it("names the shell the terminal starts, not just 'the default shell'", () => {
    // `pwsh.exe` then `powershell.exe` on Windows, `$SHELL` then `/bin/sh` elsewhere (see default_shell_spec).
    for (const source of [ptyCommandsRaw, ptySessionRaw]) {
      const prose = source
        .split("\n")
        .filter((line) => line.trimStart().startsWith("//"))
        .join("\n");
      expect(prose).not.toMatch(/the default shell/);
    }
    expect(ptyCommandsRaw).toMatch(/pwsh\.exe/);
    expect(ptyCommandsRaw).toMatch(/\$SHELL/);
  });
});
