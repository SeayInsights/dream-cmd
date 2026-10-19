# 0003 — Editor: CodeMirror 6 vs Monaco, decided by benchmark

Status: proposed. Becomes accepted when the milestone 1 benchmark is recorded here.

## Context
Monaco is the editor core of VS Code and has the most built-in language features. CodeMirror 6 is modular and smaller. Language features (completion, diagnostics) will come from LSP servers in either case.

## Leaning
CodeMirror 6, because memory is the stated priority. Replit reported Monaco and related libraries adding about 51 MB unpacked (about 5 MB gzipped) versus about 8.2 MB (1.3 MB gzipped) for CodeMirror 6 with extensions. Sourcegraph found Monaco alone was a 2.4 MB download.

## Decision
Benchmark both in week 1 of milestone 1 on the owner's real files: idle, several tabs open, and one very large file. Measure total webview memory and time to open. Record the numbers in this ADR and mark it accepted with the winner.

## Consequences
Until then, editor code sits behind a thin interface so the choice is reversible.

## Evidence
Bundle sizes come from two vendor migration write-ups. No solid runtime memory comparison was found. The claim that CodeMirror uses less memory at runtime is unverified.
