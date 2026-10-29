import { describe, expect, it } from "vitest";
import adrRaw from "../docs/adr/0013-terminal-gives-the-webview-a-shell.md?raw";
import ptyCommandsRaw from "../src-tauri/src/pty/commands.rs?raw";
import gitRaw from "../src-tauri/src/commands/git.rs?raw";
import gitWatchRaw from "../src-tauri/src/commands/git_watch.rs?raw";

// ADR 0013 is the one place that says what a script in the webview can reach through the app's own commands, so it
// has to name every command that gives it something. config.test.ts holds the list of commands to what the sources
// declare; this holds the ADR to the same sources.
const commandNames = (source: string) => [...source.matchAll(/#\[tauri::command\]\s*pub (?:async )?fn ([a-z_]+)/g)].map((m) => m[1]);

describe("ADR 0013", () => {
  it("names every terminal command and every git command", () => {
    const declared = [...commandNames(ptyCommandsRaw), ...commandNames(gitRaw), ...commandNames(gitWatchRaw)];
    expect(declared.length).toBe(9);
    const missing = declared.filter((name) => !adrRaw.includes(`\`${name}\``));
    expect(missing).toEqual([]);
  });

  it("says what the git commands let the webview read, and what they never run", () => {
    expect(adrRaw).toMatch(/file contents?/i);
    expect(adrRaw).toMatch(/filter/i);
    expect(adrRaw).toMatch(/only git/i);
  });
});
