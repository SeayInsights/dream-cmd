import { describe, expect, it } from "vitest";
import adr from "../../../docs/adr/0003-editor-codemirror-vs-monaco.md?raw";
import results from "./results.json";
import { decide, editors, scenarios, type Editor, type EditorResults } from "./decision";

// ADR 0003 says the editor is chosen by a benchmark and that the numbers are recorded in the ADR.
// This test holds the ADR to that: accepted, every measured number in the ADR matches the
// committed results, and the stated winner is what the decision rule gives for those results.
// The rule lives in decision.ts and was written before anything was measured.

const names: Record<Editor, string> = { codemirror: "CodeMirror 6", monaco: "Monaco" };
const data = results as unknown as { editors: Record<Editor, EditorResults>; winner: Editor };
const mb = (bytes: number) => Math.round(bytes / 1048576);

describe("ADR 0003 records the editor benchmark", () => {
  it("is accepted, no longer proposed", () => {
    expect(adr).toMatch(/^Status:\s*accepted/im);
    expect(adr).not.toMatch(/^Status:\s*proposed/im);
  });

  it("has results for both editors in every scenario, each from at least three runs", () => {
    for (const editor of editors) {
      for (const scenario of scenarios) {
        const entry = data.editors[editor].scenarios[scenario];
        expect(entry, `${editor} ${scenario}`).toBeDefined();
        expect(entry.runs.length, `${editor} ${scenario} runs`).toBeGreaterThanOrEqual(3);
        expect(entry.medianPrivateBytes, `${editor} ${scenario}`).toBeGreaterThan(0);
      }
    }
  });

  it("shows each measured median in the ADR table, in MB, on the row for that editor and scenario", () => {
    for (const editor of editors) {
      for (const scenario of scenarios) {
        const row = adr.split("\n").find((line) => line.startsWith(`| ${names[editor]} | ${scenario} |`));
        expect(row, `${names[editor]} ${scenario} row`).toBeDefined();
        const cells = (row ?? "").split("|").map((c) => c.trim());
        const entry = data.editors[editor].scenarios[scenario];
        expect(cells[3], `${names[editor]} ${scenario} memory`).toBe(`${mb(entry.medianPrivateBytes)}`);
      }
    }
  });

  it("names the winner the decision rule gives for these results, and the results file agrees", () => {
    const winner = decide(data);
    expect(data.winner).toBe(winner);
    expect(adr).toContain(`Winner: ${names[winner]}`);
  });

  it("states the decision rule and the bytes each editor loads", () => {
    expect(adr).toContain("## Decision rule");
    for (const editor of editors) {
      expect(adr).toContain(`${names[editor]} bundle: ${data.editors[editor].bundleBytes} bytes`);
    }
  });
});
