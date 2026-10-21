import { describe, expect, it } from "vitest";
import adr from "../../../docs/adr/0003-editor-codemirror-vs-monaco.md?raw";
import results from "./results.json";
import { decide, SCENARIO_TIMEOUT_SECONDS, TIE_BREAK_PERCENT, type Editor } from "./decision";
import { replaceResultSection } from "./write-adr-result.mjs";
import { languageFor } from "./adapter";

// ADR 0003 says the editor is chosen by a benchmark and that the numbers are recorded in the ADR.
// This test holds the ADR to that: it is accepted, every number the ADR states is the number in the
// committed results, and the stated winner is what the decision rule gives for those results. The
// rule's own behaviour is tested in decision.test.ts.

type Run = {
  privateBytes: number;
  readyMs: number | null;
  loadedBytes: number;
  processCount: number;
  position: number;
  failed: boolean;
  fullTextShown: boolean | null;
  files: { name: string; bytes: number }[];
};
type Scenario = {
  failed: boolean;
  failedRuns: number;
  runs: Run[];
  medianPrivateBytes: number;
  medianOpenMs: number;
  medianLoadedBytes: number;
};
type Data = {
  editors: Record<Editor, { bundleBytes: number; scenarios: Record<string, Scenario> }>;
  winner: Editor;
  baselineBlankPageBytes: number;
  baselineBlankRuns: number[];
  measuredAt: string;
  columns: Record<string, string>;
  machine: { cpu: string; edge: string; totalMemoryBytes: number };
};

// Written out here, not imported from decision.ts, so that changing that file cannot change what is checked.
const editors: Editor[] = ["codemirror", "monaco"];
const scenarios = ["idle", "tabs", "large-json", "large-log"];
const names: Record<Editor, string> = { codemirror: "CodeMirror 6", monaco: "Monaco" };
const median = (values: number[]) => {
  const sorted = [...values].sort((a, b) => a - b);
  const mid = Math.floor(sorted.length / 2);
  return sorted.length === 0 ? 0 : sorted.length % 2 ? sorted[mid] : (sorted[mid - 1] + sorted[mid]) / 2;
};
const data = results as unknown as Data;
const MB = 1048576;
const mb = (bytes: number) => Math.round(bytes / MB);
const cell = (editor: Editor, scenario: string): Scenario => data.editors[editor].scenarios[scenario];
const rowFor = (editor: Editor, scenario: string) =>
  (adr.split("\n").find((line) => line.startsWith(`| ${names[editor]} | ${scenario} |`)) ?? "").split("|").map((c) => c.trim());
const lessPercent = (scenario: string) => Math.round(100 * (1 - cell("codemirror", scenario).medianPrivateBytes / cell("monaco", scenario).medianPrivateBytes));
const range = (editor: Editor, scenario: string) => {
  const values = cell(editor, scenario).runs.map((run) => mb(run.privateBytes));
  return `${Math.min(...values)} to ${Math.max(...values)} MB`;
};
const withCommas = (n: number) => n.toLocaleString("en-US");

describe("ADR 0003 records the editor benchmark", () => {
  it("is accepted, no longer proposed", () => {
    expect(adr).toMatch(/^Status:\s*accepted/im);
    expect(adr).not.toMatch(/^Status:\s*proposed/im);
  });

  it("rests on at least three runs of every editor in every scenario, none failed, each showing the full text", () => {
    for (const editor of editors) {
      for (const scenario of scenarios) {
        const entry = cell(editor, scenario);
        expect(entry.runs.length, `${editor} ${scenario} runs`).toBeGreaterThanOrEqual(3);
        expect(entry.failed, `${editor} ${scenario} failed`).toBe(false);
        for (const run of entry.runs) {
          expect(run.failed, `${editor} ${scenario}`).toBe(false);
          expect(run.fullTextShown, `${editor} ${scenario} full text`).toBe(true);
        }
      }
    }
  });

  it("shows every figure in each table row, on the row for that editor and scenario", () => {
    for (const editor of editors) {
      for (const scenario of scenarios) {
        const entry = cell(editor, scenario);
        const cells = rowFor(editor, scenario);
        const label = `${names[editor]} ${scenario}`;
        expect(cells[3], `${label} memory MB`).toBe(`${mb(entry.medianPrivateBytes)}`);
        expect(cells[4], `${label} above blank MB`).toBe(`${mb(entry.medianPrivateBytes - data.baselineBlankPageBytes)}`);
        expect(cells[5], `${label} ready ms`).toBe(`${entry.medianOpenMs}`);
        expect(cells[6], `${label} loaded KB`).toBe(`${Math.round(entry.medianLoadedBytes / 1024)}`);
      }
    }
  });

  it("states the blank-browser baseline, the percentages, the run ranges, the file sizes and the machine from the results", () => {
    expect(adr).toContain(`A blank Edge with no page costs ${mb(data.baselineBlankPageBytes)} MB`);
    expect(adr).toContain(`${lessPercent("tabs")}% less with eight tabs`);
    expect(adr).toContain(`${lessPercent("large-json")}% less with the 9 MB JSON file`);
    expect(adr).toContain(`${lessPercent("large-log")}% less with the 20 MB log`);
    expect(adr).toContain(`eight tabs: CodeMirror ${range("codemirror", "tabs")}, Monaco ${range("monaco", "tabs")}`);
    const json = cell("codemirror", "large-json").runs[0].files[0].bytes;
    const log = cell("codemirror", "large-log").runs[0].files[0].bytes;
    expect(adr).toContain(`(${withCommas(json)} and ${withCommas(log)} bytes)`);
    expect(adr).toContain(data.machine.edge);
    expect(adr).toContain(data.machine.cpu.trim().split(" ").slice(0, 4).join(" "));
  });

  it("names the winner the decision rule gives for these results, and the results file agrees", () => {
    const winner = decide(data);
    expect(data.winner).toBe(winner);
    expect(adr).toContain(`Winner: ${names[winner]}`);
  });

  it("states the decision rule, what each column means, and the bytes each editor loads", () => {
    expect(adr).toContain("## Decision rule");
    expect(adr).toContain("milliseconds from the start of page load");
    for (const editor of editors) {
      expect(adr).toContain(`${names[editor]} bundle: ${data.editors[editor].bundleBytes} bytes`);
    }
  });
  it("recomputes every stored median, failure count and the baseline from the individual runs", () => {
    expect(data.baselineBlankPageBytes).toBe(median(data.baselineBlankRuns));
    expect(data.baselineBlankRuns.length).toBeGreaterThanOrEqual(3);
    for (const editor of editors) {
      for (const scenario of scenarios) {
        const entry = cell(editor, scenario);
        const ok = entry.runs.filter((run) => !run.failed);
        const label = `${editor} ${scenario}`;
        expect(entry.medianPrivateBytes, `${label} memory`).toBe(Math.round(median(entry.runs.map((run) => run.privateBytes))));
        expect(entry.medianOpenMs, `${label} ready ms`).toBe(Math.round(median(ok.map((run) => run.readyMs as number))));
        expect(entry.medianLoadedBytes, `${label} loaded bytes`).toBe(Math.round(median(entry.runs.map((run) => run.loadedBytes))));
        expect(entry.failedRuns, `${label} failed runs`).toBe(entry.runs.filter((run) => run.failed).length);
        for (const run of entry.runs) expect(run.processCount, `${label} processes`).toBeGreaterThan(0);
      }
    }
    expect(data.editors.codemirror.bundleBytes).toBe(cell("codemirror", "tabs").medianLoadedBytes);
    expect(data.editors.monaco.bundleBytes).toBe(cell("monaco", "tabs").medianLoadedBytes);
  });

  it("alternates which editor goes first in each pair of runs, in every scenario", () => {
    for (const scenario of scenarios) {
      const cm = cell("codemirror", scenario).runs;
      const mo = cell("monaco", scenario).runs;
      expect(cm.length).toBe(mo.length);
      cm.forEach((run, i) => {
        expect(run.position + mo[i].position, `${scenario} run ${i + 1}`).toBe(3);
        expect(run.position, `${scenario} run ${i + 1}`).toBe(i % 2 === 0 ? 1 : 2);
      });
    }
  });

  it("states the date, the run count, the memory of the machine, the large-file cost and the meaning of each column from the results", () => {
    expect(Number.isNaN(Date.parse(data.measuredAt))).toBe(false);
    expect(adr).toContain(`Measured on ${data.measuredAt.slice(0, 10)}`);
    expect(adr).toContain(`${cell("codemirror", "tabs").runs.length} runs per row`);
    expect(adr).toContain(`${(data.machine.totalMemoryBytes / 2 ** 30).toFixed(1)} GB`);
    const log = cell("codemirror", "large-log");
    const above = log.medianPrivateBytes - data.baselineBlankPageBytes;
    expect(adr).toContain(`CodeMirror 6 used ${mb(above)} MB above blank for the 20 MB log, about ${Math.round(above / log.runs[0].files[0].bytes)} times the size of the file`);
    for (const key of ["medianPrivateBytes", "medianOpenMs", "medianLoadedBytes", "bundleBytes"]) {
      expect(data.columns[key].trim().length, key).toBeGreaterThan(20);
    }
    expect(data.columns.medianOpenMs).toContain("start of page load");
  });

  it("measured bytes that were really loaded: every run is positive and Monaco loaded more code than CodeMirror", () => {
    for (const editor of editors) {
      for (const scenario of scenarios) {
        for (const run of cell(editor, scenario).runs) expect(run.loadedBytes, `${editor} ${scenario}`).toBeGreaterThan(0);
      }
      expect(data.editors[editor].bundleBytes, `${editor} bundle`).toBeGreaterThan(0);
    }
    expect(data.editors.monaco.bundleBytes).toBeGreaterThan(data.editors.codemirror.bundleBytes);
  });

  it("states as its decision the editor the rule chose, and not the other", () => {
    const winner = decide(data);
    const loser: Editor = winner === "codemirror" ? "monaco" : "codemirror";
    expect(adr).toContain(`- Use ${names[winner]}.`);
    expect(adr).not.toContain(`- Use ${names[loser]}.`);
  });

  it("describes the scenarios as they were run: the files opened, their languages and sizes, and the scenarios that decide", () => {
    const tabFiles = cell("codemirror", "tabs").runs[0].files;
    expect(tabFiles.length).toBe(8);
    expect(adr).toContain("eight real files from this repository");
    expect(new Set(tabFiles.map((file) => languageFor(file.name))).size).toBe(4);
    expect(adr).toContain("in four languages");
    for (const editor of editors) expect(cell(editor, "tabs").runs.every((run) => run.files.length === 8)).toBe(true);
    const jsonBytes = cell("codemirror", "large-json").runs[0].files[0].bytes;
    const logBytes = cell("codemirror", "large-log").runs[0].files[0].bytes;
    expect(adr).toContain(`(a ${mb(jsonBytes)} MB JSON file)`);
    expect(adr).toContain(`(a ${mb(logBytes)} MB log file)`);
    expect(adr).toContain("(`tabs`, `large-json`, `large-log`)");
  });

  it("is right that no measured gap reaches the tie-break boundary, as the ADR says", () => {
    expect(adr).toContain("No measured gap reaches the boundary");
    for (const scenario of ["tabs", "large-json", "large-log"]) {
      const a = cell("codemirror", scenario).medianPrivateBytes;
      const b = cell("monaco", scenario).medianPrivateBytes;
      const hi = Math.max(a, b);
      const lo = Math.min(a, b);
      expect((hi - lo) * 100, scenario).toBeGreaterThan(hi * TIE_BREAK_PERCENT);
      // and not even close: the closest gap is more than half as large again as the boundary
      expect((hi - lo) * 100, scenario).toBeGreaterThan(hi * TIE_BREAK_PERCENT * 1.5);
    }
  });

  it("has a Result section that is exactly what the generator writes from the committed results", () => {
    // Every sentence in the section, not just its figures, is held to results.json and the generator.
    expect(replaceResultSection(adr, data)).toBe(adr);
  });

  it("does that whether the checkout gave the ADR LF or CRLF line endings, and keeps whichever it was given", () => {
    const lf = adr.replace(/\r\n/g, "\n");
    const crlf = lf.replace(/\n/g, "\r\n");
    expect(replaceResultSection(lf, data)).toBe(lf);
    expect(replaceResultSection(crlf, data)).toBe(crlf);
    expect(replaceResultSection(crlf, data)).not.toBe(lf);
  });

  it("states the rule's numbers as the code has them, and says plainly what was changed after measuring", () => {
    expect(adr).toContain(`within ${TIE_BREAK_PERCENT}% of each other`);
    expect(adr).toContain(`no result within ${SCENARIO_TIMEOUT_SECONDS} seconds`);
    expect(adr).toContain("a gap of exactly 10% counts as within");
    expect(adr).toContain("treated exactly 10% as outside the tie");
    expect(adr).toContain("changed after the measurements");
    expect(adr).toContain("This sentence was added after the measurements, when a test showed the rule was silent on it");
    expect(adr).toContain("the verdict is the same under either reading");
    expect(TIE_BREAK_PERCENT).toBe(10);
  });

  it("states no memory figure of its own in the limits and consequences, where nothing would keep it in step with the results", () => {
    const start = adr.indexOf("## What this does not show");
    const end = adr.indexOf("## Evidence");
    expect(start).toBeGreaterThan(0);
    expect(end).toBeGreaterThan(start);
    const section = adr.slice(start, end);
    const figures = section.match(/\b\d+(\.\d+)? ?(MB|MiB|GB|GiB|megabytes?|gigabytes?)\b/gi) ?? [];
    // "20 MB" only names the large log file, whose exact size is checked against the results above.
    expect(figures.filter((figure) => figure.replace(" ", "") !== "20MB")).toEqual([]);
    // Any other mention of a size unit, however the number is written, is also a figure of its own.
    const units = section.match(/\b(MB|MiB|GB|GiB|megabytes?|gigabytes?)\b/gi) ?? [];
    const named = section.match(/\b20 MB\b/g) ?? [];
    expect(units.length).toBe(named.length);
    // Nor a percentage, a size in KB or a time in milliseconds: the Result section holds those.
    expect(section.match(/\d\s?(%|KB|ms|milliseconds?|seconds?)(?![a-z])/gi) ?? []).toEqual([]);
  });
});
