import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterAll, beforeAll, describe, expect, it } from "vitest";
import type { ProcessInfo } from "./memoryMeasure";

// Runs scripts/measure-memory.mjs end to end on a process table read from a JSON file (`--processes-file`), so what
// no live machine can be made to produce on demand (a member with no figure, a stray, a second instance) is exercised
// through the command line itself: its wiring of the checks, the validity rule, the exit codes and the saved file.
// This needs no Windows and no PowerShell.
const MIB = 1024 * 1024;
const host = "--webview-exe-name=app.exe";
const dir = "C:\\Users\\x\\AppData\\Local\\com.example.app\\EBWebView";
const row = (pid: number, ppid: number, name: string, mib: number | null, commandLine = ""): ProcessInfo => ({
  pid,
  ppid,
  name,
  commandLine,
  privateWorkingSet: mib === null ? null : mib * MIB,
  workingSet: mib === null ? null : mib * 2 * MIB,
  privateBytes: mib === null ? null : mib * 3 * MIB
});
const app = (): ProcessInfo[] => [
  row(1, 0, "System", 0),
  row(100, 1, "app.exe", 40, '"app.exe"'),
  row(101, 100, "msedgewebview2.exe", 60, `"msedgewebview2.exe" --embedded-browser-webview=1 ${host} --user-data-dir="${dir}"`),
  row(102, 101, "msedgewebview2.exe", 30, `"msedgewebview2.exe" --type=gpu-process --user-data-dir="${dir}" ${host}`),
  row(103, 101, "msedgewebview2.exe", 5, `"msedgewebview2.exe" --type=crashpad-handler --user-data-dir=${dir} --database=${dir}\\Crashpad`)
];

let work: string;
beforeAll(() => {
  work = mkdtempSync(join(tmpdir(), "measure-fixture-"));
});
afterAll(() => rmSync(work, { recursive: true, force: true }));

function measure(rows: ProcessInfo[] | ProcessInfo[][], ...extra: string[]) {
  const file = join(work, `p-${Math.random().toString(36).slice(2)}.json`);
  const out = join(work, `o-${Math.random().toString(36).slice(2)}.json`);
  writeFileSync(file, JSON.stringify(rows));
  const run = spawnSync(process.execPath, ["scripts/measure-memory.mjs", "--processes-file", file, "--samples", "2", "--interval", "0.01", "--out", out, ...extra], { encoding: "utf8", timeout: 60_000 });
  let saved: any = null;
  try {
    saved = JSON.parse(readFileSync(out, "utf8"));
  } catch {
    // no file when it could not measure
  }
  return { run, saved };
}

describe("scripts/measure-memory.mjs on a process table from a file", () => {
  it("measures a clean tree: exit 0, the sum of the private working sets, every sample's checks saved and reported", () => {
    const { run, saved } = measure(app(), "--pid", "100", "--label", "clean");
    expect(run.status).toBe(0);
    expect(run.stdout).toContain("clean");
    expect(run.stdout).toMatch(/\(median\): 135\.0 MiB/);
    expect(run.stdout).toMatch(/under the 600 MiB target by 465\.0 MiB/);
    expect(run.stdout).toMatch(/All 2 samples checked: no stray process and no member without a figure/);
    expect(saved.valid).toBe(true);
    expect(saved.totals).toEqual([135 * MIB, 135 * MIB]);
    expect(saved.perSample).toHaveLength(2);
    for (const s of saved.perSample) expect(s).toMatchObject({ processes: 4, incomplete: [], strays: [] });
  });

  it("gives no verdict, exit 2, for a total that leaves a member with no figure out and is under the budget: that is a lower bound", () => {
    const rows = app();
    rows[3] = row(102, 101, "msedgewebview2.exe", null, rows[3].commandLine);
    const { run, saved } = measure(rows, "--pid", "100");
    expect(run.status).toBe(2);
    expect(saved.totals).toEqual([105 * MIB, 105 * MIB]);
    for (const s of saved.perSample) expect(s.incomplete).toEqual([102]);
    expect(saved.valid).toBe(false);
    expect(run.stdout).toMatch(/samples 1 and 2 of 2 had a stray process or a member without a figure/);
    expect(run.stdout).toMatch(/NOT A VALID MEASUREMENT/);
    expect(run.stdout).toMatch(/only a lower bound and cannot show the app is under the budget/);
    expect(run.stdout).not.toMatch(/under the 600 MiB target/);
  });

  it("still says OVER, exit 3, for a lower bound that is already over the budget", () => {
    const rows = app();
    rows[3] = row(102, 101, "msedgewebview2.exe", null, rows[3].commandLine);
    const { run, saved } = measure(rows, "--pid", "100", "--budget", "100");
    expect(run.status).toBe(3);
    expect(run.stdout).toMatch(/OVER the 100 MiB target/);
    expect(run.stdout).toMatch(/lower bound/i);
    expect(saved.valid).toBe(true);
  });

  it("refuses, with --expect-webview, a tree that has no WebView2 renderer (the window had not started), and does not without it", () => {
    const bare = app().filter((p) => p.pid === 100 || p.pid === 1);
    const without = measure(bare, "--pid", "100");
    expect(without.run.status).toBe(0);
    const { run, saved } = measure(bare, "--pid", "100", "--expect-webview", "true");
    expect(run.status).toBe(2);
    expect(run.stdout).toMatch(/NOT A VALID MEASUREMENT/);
    expect(run.stdout).toMatch(/no WebView2 browser and renderer/i);
    expect(run.stdout).not.toMatch(/under the 600 MiB target/);
    expect(saved.valid).toBe(false);
  });

  it("refuses a value for --expect-webview other than true, rather than reading it as yes or as no", () => {
    for (const value of ["false", "yes", "1", ""]) {
      const { run } = measure(app(), "--pid", "100", "--expect-webview", value);
      expect(run.status, value).toBe(2);
      expect(run.stderr, value).toMatch(/--expect-webview takes true/);
      expect(run.stdout, value).toBe("");
    }
  });

  it("accepts, with --expect-webview, a tree that has a WebView2 browser and a renderer", () => {
    const withRenderer = [...app(), row(104, 101, "msedgewebview2.exe", 80, `"msedgewebview2.exe" --type=renderer --user-data-dir="${dir}" ${host}`)];
    const { run } = measure(withRenderer, "--pid", "100", "--expect-webview", "true");
    expect(run.status).toBe(0);
    expect(run.stdout).toMatch(/under the 600 MiB target/);
  });

  // The REAL shape of a renamed copy of the app sharing its WebView2 data folder (seen live in review): the copy gets no
  // children of its own; its renderer is a child of the ORIGINAL's browser process and names the ORIGINAL as its host.
  const withRenamedCopy = (): ProcessInfo[] => [
    ...app(),
    row(104, 101, "msedgewebview2.exe", 80, `"msedgewebview2.exe" --type=renderer --user-data-dir="${dir}" ${host}`),
    row(300, 1, "copy.exe", 40, '"C:\\copy\\copy.exe"')
  ];

  it("refuses a renamed copy measured from the copy with --expect-webview: its own tree has no WebView2 at all", () => {
    const { run, saved } = measure(withRenamedCopy(), "--pid", "300", "--expect-webview", "true");
    expect(run.status).toBe(2);
    expect(run.stdout).toMatch(/no WebView2 browser and renderer/i);
    expect(saved.valid).toBe(false);
  });

  it("KNOWN LIMIT: a renamed copy measured from the ORIGINAL is not detected: its renderer is in the original's tree and names the original as host", () => {
    const { run, saved } = measure(withRenamedCopy(), "--pid", "100", "--expect-webview", "true");
    expect(run.status).toBe(0);
    expect(saved.valid).toBe(true);
    // the only trace is one process more than the app has alone (5 against 4 here)
    expect(saved.perSample[0].processes).toBe(app().length - 1 + 1);
  });

  it("says in its report and in its saved file that the process table came from a file, not the machine", () => {
    const { run, saved } = measure(app(), "--pid", "100");
    expect(run.stdout).toMatch(/Process table: read from file .+\.json, NOT from the machine\./);
    expect(saved.source).toMatch(/^file .+\.json$/);
  });

  it("is not a valid measurement, exit 2 and no verdict, when an orphaned crash handler of the app is outside the tree", () => {
    const orphan = row(104, 1, "msedgewebview2.exe", 4, `"msedgewebview2.exe" --type=crashpad-handler --user-data-dir=${dir} --database=${dir}\\Crashpad`);
    const { run, saved } = measure([...app(), orphan], "--pid", "100");
    expect(run.status).toBe(2);
    expect(run.stdout).toMatch(/NOT A VALID MEASUREMENT/);
    expect(run.stdout).toContain("104");
    expect(run.stdout).not.toMatch(/under the 600 MiB target/);
    expect(run.stdout).not.toMatch(/OVER the/);
    expect(saved.valid).toBe(false);
    for (const s of saved.perSample) expect(s.strays).toEqual([104]);
  });

  it("is not a valid measurement, exit 2, when another instance of the program is running, from either instance", () => {
    // the second instance's renderer sits under the FIRST instance's browser process
    const rows = [...app(), row(200, 1, "app.exe", 40, '"C:\\other\\app.exe"'), row(210, 101, "msedgewebview2.exe", 90, `"msedgewebview2.exe" --type=renderer --user-data-dir="${dir}" ${host}`)];
    for (const pid of ["100", "200"]) {
      const { run, saved } = measure(rows, "--pid", pid);
      expect(run.status, `pid ${pid}`).toBe(2);
      expect(run.stdout).toMatch(/NOT A VALID MEASUREMENT/);
      expect(run.stdout).toMatch(/another instance/i);
      expect(run.stdout).toContain(pid === "100" ? "200" : "100");
      expect(run.stdout).not.toMatch(/under the 600 MiB target/);
      expect(saved.valid).toBe(false);
    }
  });

  it("is not a valid measurement when another instance, or a stray, is there for only ONE of the samples", () => {
    const other = [row(200, 1, "app.exe", 40, '"C:\\other\\app.exe"'), row(210, 101, "msedgewebview2.exe", 90, `"msedgewebview2.exe" --type=renderer --user-data-dir="${dir}" ${host}`)];
    const orphan = row(104, 1, "msedgewebview2.exe", 4, `"msedgewebview2.exe" --type=crashpad-handler --user-data-dir=${dir} --database=${dir}\\Crashpad`);
    for (const [name, tables] of [
      ["another instance in the first sample only", [[...app(), ...other], app()]],
      ["another instance in the second sample only", [app(), [...app(), ...other]]],
      ["a stray in the first sample only", [[...app(), orphan], app()]],
      ["a stray in the second sample only", [app(), [...app(), orphan]]]
    ] as Array<[string, ProcessInfo[][]]>) {
      const { run, saved } = measure(tables, "--pid", "100");
      expect(run.status, name).toBe(2);
      expect(run.stdout, name).toMatch(/NOT A VALID MEASUREMENT/);
      expect(saved.valid, name).toBe(false);
    }
  });

  it("uses a different table for each sample when it is given a list of tables, and the last one for any more", () => {
    const bigger = app();
    bigger[1] = row(100, 1, "app.exe", 140, '"app.exe"');
    const { saved } = measure([app(), bigger], "--pid", "100", "--samples", "3");
    expect(saved.totals).toEqual([135 * MIB, 235 * MIB, 235 * MIB]);
  });

  it("exits 3 and says over when the median is not under the budget", () => {
    const { run, saved } = measure(app(), "--pid", "100", "--budget", "100");
    expect(run.status).toBe(3);
    expect(run.stdout).toMatch(/OVER the 100 MiB target by 35\.0 MiB/);
    expect(saved.valid).toBe(true);
  });

  it("refuses a program name that two processes in the table share, naming both, and measures nothing", () => {
    const { run, saved } = measure([...app(), row(200, 1, "app.exe", 40, '"C:\\other\\app.exe"')], "--exe", "app.exe");
    expect(run.status).toBe(2);
    expect(run.stderr).toMatch(/100/);
    expect(run.stderr).toMatch(/200/);
    expect(run.stdout).toBe("");
    expect(saved).toBeNull();
  });

  it("finds the program by name when exactly one process has it", () => {
    const { run } = measure(app(), "--exe", "app.exe");
    expect(run.status).toBe(0);
    expect(run.stdout).toMatch(/Root pid 100, 4 processes/);
  });
});
