# 0003 — Editor: CodeMirror 6 vs Monaco, decided by benchmark

Status: proposed. Becomes accepted when the milestone 1 benchmark is recorded here.

## Context
Monaco is the editor core of VS Code and has the most built-in language features. CodeMirror 6 is modular and smaller. Language features (completion, diagnostics) will come from LSP servers in either case.

## Leaning
CodeMirror 6, because memory is the stated priority. Replit reported Monaco and related libraries adding about 51 MB unpacked (about 5 MB gzipped) versus about 8.2 MB (1.3 MB gzipped) for CodeMirror 6 with extensions. Sourcegraph found Monaco alone was a 2.4 MB download.

## Decision
Benchmark both in week 1 of milestone 1 on the owner's real files: idle, several tabs open, and one very large file. Measure total webview memory and time to open. Record the numbers in this ADR and mark it accepted with the winner.

## Decision rule
Written on 2026-10-21, before any number was measured, so the verdict cannot be fitted to the result. The code that applies it is `src/spikes/editor-benchmark/decision.ts`, and a test re-derives the winner from the recorded results.

**Method.** Both editors sit behind one interface (`adapter.ts`) and run the same four scenarios in Microsoft Edge, the engine WebView2 uses on Windows, each in a fresh browser started with an empty profile. The memory figure is the summed private working set of every process of that browser instance, read from Windows after the page has settled, with the median of at least three runs reported. Scenarios: `idle` (one source file open), `tabs` (eight real files from this repository, in four languages, each opened in its own tab), `large-json` (a 9 MB JSON file) and `large-log` (a 20 MB log file), the last two being real files from this machine whose contents are never stored. Both editors are set up for syntax highlighting and ordinary editing, with their standard bundled language support; Monaco's minimap is switched off because the CodeMirror setup has none.

**Rule.**
1. An editor that fails a scenario (an error, or no result within 60 seconds) loses that scenario.
2. Of the deciding scenarios (`tabs`, `large-json`, `large-log`), the editor with the lower median memory in more of them wins.
3. If, in every deciding scenario, the two are within 10% of each other, memory does not decide and CodeMirror 6 is chosen for its smaller, modular bundle.

Time to show the files and the bytes each editor loads are recorded as well but do not decide.

## Consequences
Until then, editor code sits behind a thin interface so the choice is reversible.

## Evidence
Bundle sizes come from two vendor migration write-ups. No solid runtime memory comparison was found. The claim that CodeMirror uses less memory at runtime is unverified.
