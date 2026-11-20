import { describe, expect, it } from "vitest";
import adrRaw from "../docs/adr/0013-terminal-gives-the-webview-a-shell.md?raw";
import ptyCommandsRaw from "../src-tauri/src/pty/commands.rs?raw";
import gitRaw from "../src-tauri/src/commands/git.rs?raw";
import gitWatchRaw from "../src-tauri/src/commands/git_watch.rs?raw";
import fsRaw from "../src-tauri/src/commands/fs.rs?raw";
import adrIndexRaw from "../docs/adr/README.md?raw";
import adr14Raw from "../docs/adr/0014-file-access-for-the-tree-and-the-editor.md?raw";
import adr12Raw from "../docs/adr/0012-writes-to-dream-studio-policy-and-context.md?raw";

// ADR 0013 is the one place that says what a script in the webview can reach through the app's own commands, so it
// has to name every command that gives it something. config.test.ts holds the list of commands to what the sources
// declare; this holds the ADR to the same sources.
const commandNames = (source: string) => [...source.matchAll(/#\[tauri::command\]\s*pub (?:async )?fn ([a-z_]+)/g)].map((m) => m[1]);

// The ADR's own sections, by heading, so a name has to be in the section that is meant to describe it.
const section = (heading: string) => {
  const start = adrRaw.indexOf(`## ${heading}`);
  expect(start, `no "## ${heading}" section`).toBeGreaterThanOrEqual(0);
  const next = adrRaw.indexOf("\n## ", start + 1);
  return adrRaw.slice(start, next < 0 ? undefined : next);
};

describe("ADR 0013", () => {
  it("names every terminal command somewhere, and describes every git command in its Decision", () => {
    const terminal = commandNames(ptyCommandsRaw);
    const git = [...commandNames(gitRaw), ...commandNames(gitWatchRaw)];
    expect(terminal.length).toBe(5);
    expect(git.length).toBe(4);
    const decision = section("Decision");
    expect(terminal.filter((name) => !adrRaw.includes(`\`${name}\``))).toEqual([]);
    // The introduction also lists them, which is why this reads the Decision alone.
    // A command is described where it is written with its parameters, `name(`; `git_watch.rs` and the like do not count.
    expect(git.filter((name) => !decision.includes(`\`${name}(`))).toEqual([]);
  });

  it("says what the git commands let the webview read, and what they never run", () => {
    const decision = section("Decision");
    expect(decision).toMatch(/file contents?/i);
    expect(decision).toMatch(/filter\.<name>\.clean/);
    expect(decision).toMatch(/only git is started/i);
  });

  it("says the owner can trust a repository's filters, and what that changes, as the code does", () => {
    expect(adrRaw).toMatch(/`trust_filters`/);
    expect(adrRaw).toMatch(/off by default/);
    expect(adrRaw).toMatch(/stay off/);
    expect(gitRaw).toMatch(/pub fn status_trusting\(repo: &Path, trust_filters: bool\)/);
    expect(gitRaw).toMatch(/pub fn diff_trusting\(repo: &Path, path: &str, area: DiffArea, trust_filters: bool\)/);
    // the plain functions the rest of the code and the tests use are the untrusted ones
    expect(gitRaw).toMatch(/pub fn status\(repo: &Path\)[^{]*\{\s*status_trusting\(repo, false\)/);
    expect(gitRaw).toMatch(/pub fn diff\(repo: &Path, path: &str, area: DiffArea\)[^{]*\{\s*diff_trusting\(repo, path, area, false\)/);
  });

  it("says a time limit ends everything git started, as the code does", () => {
    expect(adrRaw).toMatch(/ends everything git started too/);
    expect(gitRaw).toMatch(/ProcessTree::adopt\(&child\)/);
    // every way execute ends git ends its tree: the timeout, the cap and a failed wait
    expect(gitRaw.match(/tree\.kill\(\);/g)?.length).toBe(3);
  });

  it("says reading a repository runs no hook, as the code does", () => {
    expect(adrRaw).toMatch(/hooks switched off/);
    expect(adrRaw).toMatch(/post-index-change/);
    expect(gitRaw).toContain('"core.hooksPath=/dev/null"');
  });

  it("does not claim more than the code does", () => {
    // A response names the filters it did not run only when one governs a file it lists (see filter_notice).
    expect(adrRaw).not.toMatch(/every response carries a notice/i);
    // An untracked file is served only if git lists it as untracked and not ignored (see the Untracked arm of diff).
    expect(gitRaw).toMatch(/ls-files[\s\S]{0,200}--others[\s\S]{0,200}--exclude-standard/);
    expect(adrRaw).toMatch(/--others --exclude-standard/);
  });
});

describe("ADR 0014", () => {
  const decision = (() => {
    const start = adr14Raw.indexOf("## Decision");
    return adr14Raw.slice(start, adr14Raw.indexOf("\n## ", start + 1));
  })();

  it("describes every file command in its Decision, written with its parameters", () => {
    const files = commandNames(fsRaw);
    expect(files.length).toBe(3);
    expect(files.filter((name) => !decision.includes(`\`${name}(`))).toEqual([]);
  });

  it("states the limits and the skipped folders the code has", () => {
    const constant = (name: string) => fsRaw.match(new RegExp(`const ${name}: [a-z0-9]+ = ([^;]+);`))?.[1];
    expect(constant("MAX_ENTRIES")).toBe("5000");
    expect(decision).toContain("5000 entries");
    expect(constant("MAX_SCAN")).toBe("100_000");
    expect(decision).toContain("100,000 entries");
    expect(constant("MAX_FILE_BYTES")).toBe("10 * 1024 * 1024");
    expect(decision).toContain("10 MiB");
    const skipped = [...(fsRaw.match(/const SKIPPED: \[&str; \d+\] = \[([^\]]*)\]/)?.[1] ?? "").matchAll(/"([^"]+)"/g)].map((m) => m[1]);
    expect(skipped).toEqual([".git", "node_modules", "target"]);
    expect(skipped.filter((name) => !decision.includes(`\`${name}\``))).toEqual([]);
  });

  it("says what is refused beyond a path that leaves the folder: a pipe or device, and a save over a changed file", () => {
    expect(decision).toMatch(/not a regular file or a directory/);
    expect(decision).toMatch(/named pipe/);
    expect(decision).toMatch(/`conflict`/);
    expect(fsRaw).toMatch(/it is not a regular file/);
  });

  it("says how a save tells a changed file from an unchanged one, as the code does", () => {
    expect(decision).toMatch(/hash of its bytes/);
    expect(fsRaw).toMatch(/fn content_hash/);
    expect(fsRaw).toMatch(/fn version_on_disk/);
  });

  it("is listed in the index of decisions", () => {
    expect(adrIndexRaw).toContain("(0014-file-access-for-the-tree-and-the-editor.md)");
  });
});

// ADR 0012 says how the write path was tested, in numbers that were measured (review of work order 3a5b10f0, round 2: a
// claim of test strength that did not add up was a finding). The numbers are held here so they cannot drift from the
// sentence, and so that a claim in a pull request body is also a claim in the repository, where a test can read it.
describe("ADR 0012 on the write path's tests", () => {
  const one = (text: string) => text.replace(/\s+/g, " ");
  it("gives the number of breakages and how many were caught, and says which one was not and why", () => {
    const adr = one(adr12Raw);
    expect(adr).toContain("breaking the module 47 ways");
    expect(adr).toContain("a test or the guard caught 46 of them");
    expect(adr).toContain("The 47th, removing the kill of the whole process tree on a timeout, is not caught on Windows");
    expect(adr).toContain("where the job object ends the helper anyway, and is caught on Linux");
    // the numbers add up: all but one
    expect(47 - 46).toBe(1);
  });
});
