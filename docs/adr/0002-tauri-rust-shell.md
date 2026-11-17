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
Work order c419f691. The release build (`npx tauri build --no-bundle`, Cargo's default release profile, 11,481,088 bytes) was started, driven through the real window to five states, and measured with `scripts/measure-workspace-memory.mjs` and `scripts/measure-memory.mjs`. Each state was left alone for 15 seconds, then sampled 5 times, 5 seconds apart; the median of the five is that run's figure for the state. There were 6 full runs: 2 by the author and 1 by an independent reviewer with the first version of the tool, then 3 by the author after per-sample checks were added. The raw samples are in `docs/measurements/2026-10-30-memory.json`; `src/tools/memoryBudget.test.ts` holds this section to that record, recomputing from the samples.

The figure is the private working set summed over `dream-command.exe` and every process below it (the WebView2 browser, gpu, renderer, utility and crash-handler processes, and, once the terminal is started, `pwsh.exe` and its `conhost.exe`). It is what Task Manager shows as "Memory (active private working set)" and, unlike the plain working set, does not count a page shared between processes once per process. MiB below is 1,048,576 bytes, the unit Task Manager calls MB. The two other measures are given beside it, for the last sample of each run, because the Decision did not say which "memory" it meant.

| state | processes | lowest median (MiB) | highest median (MiB) | working set summed (MiB) | private bytes (MiB) |
|---|---|---|---|---|---|
| launched | 7 | 107.8 | 130.2 | 397.0 to 434.8 | 192.5 to 288.5 |
| project-open | 7 | 111.8 | 124.6 | 405.6 to 430.5 | 201.3 to 267.6 |
| changes | 7 | 111.7 | 126.1 | 404.1 to 432.8 | 216.3 to 273.1 |
| terminal | 9 | 138.2 | 147.7 | 513.1 to 533.8 | 229.2 to 242.1 |
| panel-closed | 9 | 141.0 | 149.3 | 516.4 to 536.9 | 281.3 to 294.1 |

States: launched is the app just started; project-open has the Files panel on a folder with three files open in the editor (`package.json`, `README.md`, `src/App.tsx`); changes adds the Changes tab (git status and a watcher); terminal adds the Terminal tab with a shell started and used once; panel-closed closes the panel again, which keeps the workspace alive, hidden.

**Result:** under the 600 MiB target in every state of every run, by the private working set. The largest median in any run is 149.3 MiB, which leaves 450.7 MiB. The medians of one state differ between runs; they differ by at most 22.4 MiB (the launched state: 107.8 MiB in one run, 130.2 MiB in the independent reviewer's; the highest launched median is that run's, and its cause was not investigated). The summed working set, which counts shared pages once per process, is higher (up to 536.9 MiB with the panel closed) and is still under 600 MiB; it overstates the memory the system actually holds.

**The debugging port.** In the full runs the app is started with the WebView2 remote debugging port open, and a DevTools session stays attached for the whole run, because the window is driven over it. That is part of what the full-run figures measure. Launched without the debugging port, 3 launches measured 102.7 to 106.1 MiB (medians), against 107.8 to 130.2 MiB with it (the launched state of every full run). This is not a controlled comparison: the no-port launches were measured about 25 seconds after the process started (10 seconds fixed, then the 15-second settle), the full-run launched state after the window had appeared and a DevTools session had attached, then the same settle. The launch-only mode now waits until the tree has a WebView2 renderer instead of the fixed 10 seconds; each of the 3 recorded no-port launches had a WebView2 browser and a renderer in its tree in its last sample.

**Nothing left out of the tree.** A stray is a WebView2 process that names this app as its host or uses its WebView2 data folder but is not below it; a stray is reported and not counted. The first version of the tool looked only for the host name, which the crash handler does not carry, and kept the stray and missing-figure checks for the last sample of each state only. After review the tool also matches the data folder and keeps every sample's checks. Windows gives a second instance of a WebView2 app the first instance's browser process, so two instances of this app cannot be measured apart from each other: the tool now refuses, with exit code 2 and "NOT A VALID MEASUREMENT" and no verdict, if another process of the program is running or any sample had a stray. That check was added after the runs; each run stopped its app before the next started, none was running when the sequence began, and every state of every run has 7 or 9 processes, which is one instance. With `--expect-webview true`, which the driver now passes, it also refuses a sample whose tree has no WebView2 browser and renderer: the window had not started, or its WebView2 belongs to another instance. It gives no verdict, and exits 2, when the total leaves out a member with no figure and is under the budget: a lower bound can show over, never under. It cannot see a renamed copy of the app that shares its data folder when measured from the original (the copy's renderer sits under the original's browser process and names the original as its host, so it shows only as one process more); measured from the copy, `--expect-webview` refuses it. It cannot see two instances that have both only just started, nor one that starts and exits between two samples. In the last sample of every state of every recorded run the tree held a WebView2 browser and a renderer (the roles were kept for the last sample only); the recorded runs were not made with `--expect-webview`. In the 3 runs with per-sample checks and the 3 no-port launches, every sample had the same number of processes as its state's last sample. The process table came from the machine in every run; the tool's `--processes-file` option, which exists for tests, says in its report and its saved file that its table was not the machine's. In the 3 runs made after the per-sample checks were added (75 samples), no sample had a stray process or a member without a figure. The other 3 runs checked only the last sample of each state. An independent reviewer also searched the machine for processes naming this app outside its tree after a fresh launch and found none.

**What this does not cover:**
- One machine: Windows 11 Home 10.0.26300, 32 GiB RAM, an 8-core Ryzen 7 9800X3D, WebView2 runtime 156.0.4314.50, with other work running (CPU load was read once, 41%, before the build; it was not read during the runs).
- The project is this repository: 214 tracked files, three small files open. It is not a large project and not large files; the editor's 10 MiB file limit and the tree's 5,000-entry limit are not exercised.
- No agents are running, because none exist yet. The terminal is one PowerShell session used once. Memory with agent sessions, several terminals or a thread of 1,000 messages (spec SC-004) is unmeasured.
- Idle after a settle period, not under use: nothing here says how memory moves while editing or while output streams.
- The release bundle is 1,287,344 bytes (1,287.34 kB) of JavaScript with CodeMirror and xterm loaded at start. Whether loading them only when the Files panel opens would lower the launch figure (about 103 to 112 MiB in the author's runs) was not tried.
- VS Code was not re-measured; the 5.1 GB in Context is from 2026-10-19.

## Evidence
Tauri-vs-Electron numbers in blogs vary widely (for example Tauri 30–85 MB versus Electron 100–450 MB idle) and are mostly marketing. Do not rely on them. Our own measurements decide.
