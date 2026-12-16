// What the README must say about the harness, and what the repository must ignore of what it writes. These are claims a
// person relies on before running it: that the commit under test is trusted code, what is deleted, and that evidence
// folders and bytecode do not get committed.
import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";

const read = (relative: string) => readFileSync(new URL(relative, import.meta.url), "utf8").replace(/\r\n/g, "\n");
const readme = read("./README.md");

/** The text under the first heading that matches, up to the next heading of the same or a higher level. */
function section(text: string, heading: RegExp): string {
  const lines = text.split("\n");
  const start = lines.findIndex((l) => /^#{1,6} /.test(l) && heading.test(l));
  if (start < 0) return "";
  const level = /^(#+)/.exec(lines[start]!)![1]!.length;
  const rest = lines.slice(start + 1);
  const end = rest.findIndex((l) => /^(#+) /.test(l) && /^(#+)/.exec(l)![1]!.length <= level);
  return (end < 0 ? rest : rest.slice(0, end)).join("\n");
}

describe("the README says what the harness trusts", () => {
  const trust = section(readme, /trust/i);

  it("has a section about trust", () => {
    expect(trust.length).toBeGreaterThan(200);
  });

  it("says the commit under test is built and run on this machine as code it trusts, and that this is not a sandbox", () => {
    expect(trust).toMatch(/not a sandbox/i);
    expect(trust).toMatch(/npm ci/);
    expect(trust).toMatch(/tauri build/);
    expect(trust).toMatch(/build scripts|install scripts|build\.rs/i);
  });

  it("says which of the developer's environment the commit is given, and what it is not", () => {
    expect(trust).toMatch(/environment/i);
    expect(trust).toMatch(/token|secret|password|credential/i);
    // the limit itself, said whole: what the commit can still read once its secrets are left out
    expect(trust).toMatch(/can still read your files/i);
    expect(trust).toMatch(/ssh keys/i);
    expect(trust).toMatch(/credential store/i);
  });

  it("names every variable the harness leaves out, the ones the code drops and no others", () => {
    const code = read("./lib/app.ts");
    const names = /const SECRET_NAME = \/\((.*?)\)\/i;/.exec(code)?.[1]?.split("|") ?? [];
    const prefixes = /const SECRET_PREFIX = \/\^\((.*?)\)\/i;/.exec(code)?.[1]?.split("|") ?? [];
    expect(names.length).toBeGreaterThanOrEqual(8);
    expect(prefixes.length).toBeGreaterThanOrEqual(5);
    // a pattern with an optional underscore (API_?KEY) is written in the README with the underscore
    const written = (word: string) => word.replace("_?", "_");
    for (const word of names.filter((n) => n !== "AUTH_SOCK")) expect(trust, word).toContain(written(word));
    expect(trust).toContain("SSH_AUTH_SOCK");
    for (const prefix of prefixes) expect(trust, prefix).toContain("`" + prefix + "`");
  });

  it("says to use a machine or account without credentials for a ref that is not yours", () => {
    expect(trust).toMatch(/throwaway|virtual machine|VM|account without/i);
  });
});

describe("the README says what the harness does not cover", () => {
  const limits = section(readme, /does not cover/i);

  it("has the section, and it is not empty", () => {
    expect(limits.length).toBeGreaterThan(1000);
  });

  it("says the debugging port has no password and that it answers on this machine only", () => {
    expect(limits).toMatch(/debugging port has no password/i);
    expect(limits).toContain("127.0.0.1");
  });

  it("says an interrupted run is not cleaned up", () => {
    expect(limits).toMatch(/interrupted run is not cleaned up/i);
    expect(limits).toMatch(/Ctrl-C/);
  });

  it("says the app is ended by pid and that the start time is not checked again just before", () => {
    expect(limits).toContain("taskkill /T /F");
    expect(limits).toMatch(/start time[^.]*not checked again/i);
  });

  it("says what is deleted by name, and warns not to point --target-dir at src-tauri\\target", () => {
    expect(limits).toMatch(/delete (it )?by name/i);
    expect(limits).toContain("behavior-work");
    expect(limits).toContain("--target-dir");
    expect(limits).toContain("src-tauri\\target");
  });
});

describe("the README says what a run deletes and how the real-app test is run", () => {
  it("names the temporary work folder each run empties", () => {
    expect(readme).toMatch(/behavior-work/);
  });

  it("says that BEHAVIOR_EXE runs the test that drives the real app, and that without it the test is skipped", () => {
    const at = readme.indexOf("BEHAVIOR_EXE");
    expect(at).toBeGreaterThan(-1);
    expect(readme.slice(at - 300, at + 500)).toMatch(/skipped/i);
  });

  it("says a run refuses an exe that does not carry the harness identifier", () => {
    expect(readme).toMatch(/refuses (an|any) (exe|build|executable)[^.]*identifier/i);
  });
});

describe("the repository ignores what the harness and its scripts write", () => {
  const ignored = read("../.gitignore").split("\n").map((l) => l.trim());

  it("ignores the folder the harness writes evidence to by default", () => {
    expect(ignored).toContain("behavior/run-output");
  });

  it("ignores Python bytecode", () => {
    expect(ignored).toContain("__pycache__/");
  });
});
