import { describe, expect, it } from "vitest";
import adr from "../../../docs/adr/0003-editor-codemirror-vs-monaco.md?raw";
import results from "./results.json";
import { decide, editors, scenarios, type Editor } from "./decision";

// ADR 0003 says the editor is chosen by a benchmark and that the numbers are recorded in the ADR.
// This test holds the ADR to that: it is accepted, every number the ADR states is the number in the
// committed results, and the stated winner is what the decision rule gives for those results. The
// rule's own behaviour is tested in decision.test.ts.

type Run = { privateBytes: number; failed: boolean; fullTextShown: boolean | null; files: { name: string; bytes: number }[] };
type Scenario = {
  failed: boolean;
  runs: Run[];
  medianPrivateBytes: number;
  medianOpenMs: number;
  medianLoadedBytes: number;
};
type Data = {
  editors: Record<Editor, { bundleBytes: number; scenarios: Record<string, Scenario> }>;
  winner: Editor;
  baselineBlankPageBytes: number;
  machine: { cpu: string; edge: string };
};

const names: Record<Editor, string> = { codemirror: "CodeMirror 6", monaco: "Monaco" };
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
});
