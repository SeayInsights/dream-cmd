// Rebuilds the "## Result" section of ADR 0003 from results.json, so no number in it is typed by hand.
// Run from anywhere: node src/spikes/editor-benchmark/write-adr-result.mjs
// adr-recorded.test.ts requires the committed section to equal what renderResultSection gives.
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { TIE_BREAK_PERCENT } from "./decision.ts";

const MB = 1048576;
const mb = (b) => Math.round(b / MB);
const names = { codemirror: "CodeMirror 6", monaco: "Monaco" };
const scenarios = ["idle", "tabs", "large-json", "large-log"];
const deciding = ["tabs", "large-json", "large-log"];

export const RESULT_START = "## Result\n";
export const RESULT_END = "## What this does not show";

// The prose below says CodeMirror used less memory everywhere and by more than the tie-break gap, so it
// refuses to be written for results where that is not true.
export function renderResultSection(r) {
  const cell = (e, s) => r.editors[e].scenarios[s];
  const less = (s) => Math.round(100 * (1 - cell("codemirror", s).medianPrivateBytes / cell("monaco", s).medianPrivateBytes));
  const range = (e, s) => {
    const v = cell(e, s).runs.map((x) => mb(x.privateBytes));
    return `${Math.min(...v)} to ${Math.max(...v)} MB`;
  };
  for (const s of deciding) {
    const a = cell("codemirror", s).medianPrivateBytes;
    const b = cell("monaco", s).medianPrivateBytes;
    if (!(a < b)) throw new Error(`CodeMirror did not use less memory in ${s}; the prose below must be rewritten`);
    if ((b - a) * 100 <= b * TIE_BREAK_PERCENT) throw new Error(`the gap in ${s} is within the tie-break; the prose below must be rewritten`);
  }
  if (r.winner !== "codemirror") throw new Error("the prose below assumes CodeMirror won");
  const json = cell("codemirror", "large-json").runs[0].files[0].bytes;
  const log = cell("codemirror", "large-log").runs[0].files[0].bytes;
  const runsPer = cell("codemirror", "tabs").runs.length;
  const baselineRuns = r.baselineBlankRuns.map(mb).join(", ");
  const cmLogAbove = cell("codemirror", "large-log").medianPrivateBytes - r.baselineBlankPageBytes;
  const logTimes = Math.round(cmLogAbove / log);

  let rows = "";
  for (const e of ["codemirror", "monaco"]) {
    for (const s of scenarios) {
      const x = cell(e, s);
      rows += `| ${names[e]} | ${s} | ${mb(x.medianPrivateBytes)} | ${mb(x.medianPrivateBytes - r.baselineBlankPageBytes)} | ${x.medianOpenMs} | ${Math.round(x.medianLoadedBytes / 1024)} |\n`;
    }
  }
  const date = r.measuredAt.slice(0, 10);
  const cpu = r.machine.cpu.trim().replace(/\s+/g, " ");
  const ram = (r.machine.totalMemoryBytes / 2 ** 30).toFixed(1);

  return `${RESULT_START}Measured on ${date} on the owner's machine (${cpu}, ${ram} GB, Windows 11) in Microsoft Edge ${r.machine.edge}, ${runsPer} runs per row, medians shown. Every run is in \`src/spikes/editor-benchmark/results.json\`, including the individual baseline runs. A blank Edge with no page costs ${mb(r.baselineBlankPageBytes)} MB (the median of ${baselineRuns} MB), so "above blank" subtracts it. "Ready ms" is milliseconds from the start of page load until the last file is shown, so it includes loading the editor's code, fetching the file and mounting. "Loaded KB" is what the page requested from the local server, including worker scripts and language chunks.

| Editor | Scenario | Memory MB | Above blank MB | Ready ms | Loaded KB |
|---|---|---|---|---|---|
${rows}
Winner: CodeMirror 6.

CodeMirror 6 used less memory in every scenario: ${less("tabs")}% less with eight tabs, ${less("large-json")}% less with the 9 MB JSON file and ${less("large-log")}% less with the 20 MB log, so rule 2 applies and rule 3 does not. Runs were tight (eight tabs: CodeMirror ${range("codemirror", "tabs")}, Monaco ${range("monaco", "tabs")}), so the gaps are far outside run-to-run noise. Both editors showed both large files in full (${json.toLocaleString("en-US")} and ${log.toLocaleString("en-US")} bytes): after each run's memory was sampled, the page read the text back from the editor and compared it with its own fetched copy of the file, ignoring line-ending differences, and every run matched. Bytes loaded in the eight-tab scenario: CodeMirror 6 bundle: ${r.editors.codemirror.bundleBytes} bytes; Monaco bundle: ${r.editors.monaco.bundleBytes} bytes. Only memory decides; time and bytes are for reference.

Cost of a large file: CodeMirror 6 used ${mb(cmLogAbove)} MB above blank for the 20 MB log, about ${logTimes} times the size of the file.

`;
}

// Returns the ADR text with its Result section replaced. A checkout on Windows may give the ADR CRLF line
// endings; the text is handled as LF and its original endings are put back.
export function replaceResultSection(adrText, results) {
  const crlf = adrText.includes("\r\n");
  const lf = adrText.replace(/\r\n/g, "\n");
  const start = lf.indexOf(RESULT_START);
  const end = lf.indexOf(RESULT_END);
  if (start < 0 || end < 0 || end < start) throw new Error("the Result section markers were not found in the ADR");
  const replaced = lf.slice(0, start) + renderResultSection(results) + lf.slice(end);
  return crlf ? replaced.replace(/\n/g, "\r\n") : replaced;
}

const here = path.dirname(fileURLToPath(import.meta.url));
if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const adrPath = path.resolve(here, "../../../docs/adr/0003-editor-codemirror-vs-monaco.md");
  const results = JSON.parse(fs.readFileSync(path.join(here, "results.json"), "utf8"));
  fs.writeFileSync(adrPath, replaceResultSection(fs.readFileSync(adrPath, "utf8"), results));
  console.log(`Result section of ${path.relative(process.cwd(), adrPath)} regenerated from results.json.`);
}
