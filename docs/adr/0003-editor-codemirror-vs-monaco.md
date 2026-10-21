# 0003 — Editor: CodeMirror 6 vs Monaco, decided by benchmark

Status: accepted (2026-10-21). The benchmark is recorded below.

## Context
Monaco is the editor core of VS Code and has the most built-in language features. CodeMirror 6 is modular and smaller. Language features (completion, diagnostics) will come from LSP servers in either case.

## Leaning
CodeMirror 6, because memory is the stated priority. Replit reported Monaco and related libraries adding about 51 MB unpacked (about 5 MB gzipped) versus about 8.2 MB (1.3 MB gzipped) for CodeMirror 6 with extensions. Sourcegraph found Monaco alone was a 2.4 MB download.

## Decision
Benchmark both in week 1 of milestone 1 on the owner's real files: idle, several tabs open, and one very large file. Measure total webview memory and time to open. Record the numbers in this ADR and mark it accepted with the winner.

## Decision rule
The prose of this rule was written and committed on 2026-10-21 (commit 73f8536) before any number was measured, so the verdict could not be fitted to the result. Its code form, `src/spikes/editor-benchmark/decision.ts`, was committed with the results. `decision.test.ts` tests that code on made-up data, including cases the real data never reached, and `adr-recorded.test.ts` re-derives the winner from the recorded results.

**Method.** Both editors sit behind one interface (`adapter.ts`) and run the same four scenarios in Microsoft Edge, the engine WebView2 uses on Windows, each in a fresh browser started with an empty profile. The memory figure is the summed private working set of every process of that browser instance, read from Windows after the page has settled, with the median of at least three runs reported. Scenarios: `idle` (one source file open), `tabs` (eight real files from this repository, in four languages, each opened in its own tab), `large-json` (a 9 MB JSON file) and `large-log` (a 20 MB log file), the last two being real files from this machine whose contents are never stored. Both editors are set up for syntax highlighting and ordinary editing, with their standard bundled language support; Monaco's minimap is switched off because the CodeMirror setup has none.

**Rule.**
1. An editor that fails a scenario (an error, or no result within 60 seconds) loses that scenario.
2. Of the deciding scenarios (`tabs`, `large-json`, `large-log`), the editor with the lower median memory in more of them wins. An equal number of wins, which needs a scenario both editors failed, goes to CodeMirror 6 as in rule 3. This sentence was added after the measurements, when a test showed the rule was silent on it; the measured data never reached that case.
3. If, in every deciding scenario, the two are within 10% of each other, memory does not decide and CodeMirror 6 is chosen for its smaller, modular bundle. The gap is taken as a share of the higher figure, and a gap of exactly 10% counts as within. The code committed before the measurements treated exactly 10% as outside the tie; this sentence and the code were changed after the measurements, because the written rule says "within". No measured gap reaches the boundary, so the verdict is the same under either reading.

Time to show the files and the bytes each editor loads are recorded as well but do not decide.

## Result
Measured on 2026-10-21 on the owner's machine (AMD Ryzen 7 9800X3D 8-Core Processor, 31.6 GB, Windows 11) in Microsoft Edge 155.0.4283.62, 3 runs per row, medians shown. Every run is in `src/spikes/editor-benchmark/results.json`, including the individual baseline runs. A blank Edge with no page costs 192 MB (the median of 195, 192, 188 MB), so "above blank" subtracts it. "Ready ms" is milliseconds from the start of page load until the last file is shown, so it includes loading the editor's code, fetching the file and mounting. "Loaded KB" is what the page requested from the local server, including worker scripts and language chunks.

| Editor | Scenario | Memory MB | Above blank MB | Ready ms | Loaded KB |
|---|---|---|---|---|---|
| CodeMirror 6 | idle | 209 | 17 | 219 | 683 |
| CodeMirror 6 | tabs | 225 | 33 | 374 | 683 |
| CodeMirror 6 | large-json | 255 | 63 | 313 | 683 |
| CodeMirror 6 | large-log | 390 | 198 | 884 | 683 |
| Monaco | idle | 342 | 150 | 284 | 11428 |
| Monaco | tabs | 386 | 194 | 499 | 12501 |
| Monaco | large-json | 388 | 197 | 592 | 4531 |
| Monaco | large-log | 474 | 282 | 1118 | 4382 |

Winner: CodeMirror 6.

CodeMirror 6 used less memory in every scenario: 42% less with eight tabs, 34% less with the 9 MB JSON file and 18% less with the 20 MB log, so rule 2 applies and rule 3 does not. Runs were tight (eight tabs: CodeMirror 223 to 230 MB, Monaco 383 to 386 MB), so the gaps are far outside run-to-run noise. Both editors showed both large files in full (9,340,374 and 20,971,520 bytes): after each run's memory was sampled, the page read the text back from the editor and compared it with its own fetched copy of the file, ignoring line-ending differences, and every run matched. Bytes loaded in the eight-tab scenario: CodeMirror 6 bundle: 699853 bytes; Monaco bundle: 12800589 bytes. Only memory decides; time and bytes are for reference.

Cost of a large file: CodeMirror 6 used 198 MB above blank for the 20 MB log, about 10 times the size of the file.

## What this does not show
- It ran headless Edge, not WebView2 inside the Tauri app. They share an engine, but absolute figures will differ, and the blank-browser cost shown in the Result section is inside every figure. The comparison between the editors is what was measured.
- Monaco ran with its standard setup, including its TypeScript, CSS, JSON and HTML language workers. Monaco configured without its built-in language services (which LSP is meant to replace) was not measured and would narrow the gap; by how much is unknown.
- Typing and scrolling latency, search, very long lines and accessibility were not measured.
- Files were highlighted as plain text for the two large cases in both editors.
- Within each pair of runs the editors alternated who went first. Which editor went first in each pair is recorded as `position` in `results.json`. The spread of the runs is small, so no order effect shows, but it was not tested separately.
- The memory figure is the whole browser, including its network, GPU and utility processes. Those cost the same for both editors, which is why the blank-browser baseline is shown in the Result section.

## Consequences
- Use CodeMirror 6. Editor code stays behind the thin interface in `src/spikes/editor-benchmark/adapter.ts`, so a later change stays cheap; that adapter and its contract test are the starting point for the editor work order.
- A 20 MB file cost CodeMirror many times its own size in memory (the figure is under Result). The editor work order must decide a large-file policy (for example a read-only plain view above a size limit) instead of opening anything in the full editor.
- The spike lives under `src/spikes/editor-benchmark/` with its own dependencies so the app's `package.json` is untouched until the editor work order adopts CodeMirror.
- Monaco 0.57.0 depends on a `dompurify` version with two low-severity advisories (`npm audit`, 2026-10-21; the suggested fix is to downgrade to 0.56). It did not decide anything here.

## Evidence
Our own measurement (above) replaces the earlier reliance on vendor write-ups: Replit's reported bundle sizes (about 51 MB unpacked for Monaco and related libraries against about 8.2 MB for CodeMirror 6) and Sourcegraph's 2.4 MB Monaco download point the same way as the loaded bytes measured here. The claim that CodeMirror uses less memory at runtime, previously unverified, held in all four scenarios.
