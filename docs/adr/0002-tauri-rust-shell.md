# 0002 — Tauri 2 + Rust shell with a webview UI

Status: accepted (2026-10-19). The milestone 1 memory benchmark passed on 2026-10-30 (see Measurement); revisit if a later one fails.

## Context
The goal is a much lighter alternative to VS Code. Measured on the owner's machine on 2026-10-19: VS Code used about 5.1 GB private memory across 18 processes (3 windows, with extensions). Electron bundles a Chromium per app; Tauri uses the system webview (WebView2 on Windows) with a Rust backend.

## Decision
Use Tauri 2 with a Rust core and the existing React/Vite UI. Target idle memory under about 600 MB across all processes with a project open and no agents running. That target was an estimate when this was decided; the workspace as built was measured against it on 2026-10-30 (see Measurement).

## Alternatives rejected
- **Electron or a VS Code fork (Code-OSS, Theia):** carries the memory and maintenance cost we are trying to avoid.
- **Python UI (Qt or webview wrapper):** an interpreter on top of the same webview cost, and weaker for concurrent PTYs, watchers and LSP processes.
- **Fully native Rust UI (Zed's GPUI, Slint, egui, iced):** leanest in principle, but editor, terminal and diff widgets would all be built from scratch. Per 2026 survey summaries, GPUI lacks a built-in text input widget and had an IME bug; iced had weak accessibility and IME support; Slint and egui look strongest for text input; Slint needs a paid licence for closed source. Kept as the fallback if the benchmark fails.

## Consequences
WebView2 still spawns several processes, so there is a floor of roughly a hundred MB. We must benchmark on Windows with realistic files and enforce the budget each milestone. UI code must call only the `DreamCommandClient` interface, never Tauri `invoke` directly, so a browser build stays possible.

## Measurement (2026-10-30)
Work order c419f691. The release build (`npx tauri build --no-bundle`, Cargo's default release profile, 11,481,088 bytes) was started, driven through the real window to five states, and measured with `scripts/measure-workspace-memory.mjs` and `scripts/measure-memory.mjs`. Each state was left alone for 15 seconds, then sampled 5 times, 5 seconds apart; the table gives the median of the five. The whole sequence was run twice. The raw samples are in `docs/measurements/2026-10-30-memory.json`; `src/tools/memoryBudget.test.ts` holds this section to that record.

The figure is the private working set summed over `dream-command.exe` and every process below it (the WebView2 browser, gpu, renderer, utility and crash-handler processes, and, once the terminal is started, `pwsh.exe` and its `conhost.exe`). It is what Task Manager shows as "Memory (active private working set)" and, unlike the plain working set, does not count a page shared between processes once per process. MiB below is 1,048,576 bytes, the unit Task Manager calls MB. The two other measures are given beside it for the last sample of each run, because the Decision did not say which "memory" it meant.

| state | processes | private working set, run 1 (MiB) | run 2 (MiB) | working set summed (MiB) | private bytes (MiB) |
|---|---|---|---|---|---|
| launched | 7 | 112.3 | 107.8 | 397.0 to 413.7 | 247.7 to 250.8 |
| project-open | 7 | 114.5 | 111.8 | 411.6 to 419.3 | 201.3 to 264.5 |
| changes | 7 | 116.6 | 113.6 | 411.4 to 421.9 | 216.3 to 260.6 |
| terminal | 9 | 143.8 | 143.3 | 519.7 to 530.1 | 233.3 to 234.9 |
| panel-closed | 9 | 145.6 | 144.4 | 523.0 to 532.3 | 286.5 to 287.1 |

States: launched is the app just started; project-open has the Files panel on a folder with three files open in the editor (`package.json`, `README.md`, `src/App.tsx`); changes adds the Changes tab (git status and a watcher); terminal adds the Terminal tab with a shell started and used once; panel-closed closes the panel again, which keeps the workspace alive, hidden.

**Result:** under the 600 MiB target in every measured state, by the private working set. The largest median is 145.6 MiB, which leaves 454.4 MiB. The summed working set, which counts shared pages once per process, is higher (up to 532.3 MiB with the terminal) and is still under 600 MiB; it overstates the memory the system actually holds. No process was missing a figure and no WebView2 process of this app was left outside the tree.

**What this does not cover:**
- One machine: Windows 11 Home 10.0.26300, 32 GiB RAM, an 8-core Ryzen 7 9800X3D, WebView2 runtime 156.0.4314.50, with other work running (CPU load was read once, 41%, before the build; it was not read during the runs). The two runs agree within 4.5 MiB in every state.
- The project is this repository: 214 tracked files, three small files open. It is not a large project and not large files; the editor's 10 MiB file limit and the tree's 5,000-entry limit are not exercised.
- No agents are running, because none exist yet. The terminal is one PowerShell session used once. Memory with agent sessions, several terminals or a thread of 1,000 messages (spec SC-004) is unmeasured.
- Idle after a settle period, not under use: nothing here says how memory moves while editing or while output streams.
- The release bundle is 1,287.34 kB of JavaScript with CodeMirror and xterm loaded at start. Whether loading them only when the Files panel opens would lower the launch figure (about 112 MiB) was not tried.
- VS Code was not re-measured; the 5.1 GB in Context is from 2026-10-19.

## Evidence
Tauri-vs-Electron numbers in blogs vary widely (for example Tauri 30–85 MB versus Electron 100–450 MB idle) and are mostly marketing. Do not rely on them. Our own measurements decide.
