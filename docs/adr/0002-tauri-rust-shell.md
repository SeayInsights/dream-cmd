# 0002 — Tauri 2 + Rust shell with a webview UI

Status: accepted (2026-10-19). Revisit if the milestone 1 memory benchmark fails.

## Context
The goal is a much lighter alternative to VS Code. Measured on the owner's machine on 2026-10-19: VS Code used about 5.1 GB private memory across 18 processes (3 windows, with extensions). Electron bundles a Chromium per app; Tauri uses the system webview (WebView2 on Windows) with a Rust backend.

## Decision
Use Tauri 2 with a Rust core and the existing React/Vite UI. Target idle memory under about 600 MB across all processes with a project open and no agents running. That target is an estimate to be validated, not a measurement.

## Alternatives rejected
- **Electron or a VS Code fork (Code-OSS, Theia):** carries the memory and maintenance cost we are trying to avoid.
- **Python UI (Qt or webview wrapper):** an interpreter on top of the same webview cost, and weaker for concurrent PTYs, watchers and LSP processes.
- **Fully native Rust UI (Zed's GPUI, Slint, egui, iced):** leanest in principle, but editor, terminal and diff widgets would all be built from scratch. Per 2026 survey summaries, GPUI lacks a built-in text input widget and had an IME bug; iced had weak accessibility and IME support; Slint and egui look strongest for text input; Slint needs a paid licence for closed source. Kept as the fallback if the benchmark fails.

## Consequences
WebView2 still spawns several processes, so there is a floor of roughly a hundred MB. We must benchmark on Windows with realistic files and enforce the budget each milestone. UI code must call only the `DreamCommandClient` interface, never Tauri `invoke` directly, so a browser build stays possible.

## Evidence
Tauri-vs-Electron numbers in blogs vary widely (for example Tauri 30–85 MB versus Electron 100–450 MB idle) and are mostly marketing. Do not rely on them. Our own measurements decide.
