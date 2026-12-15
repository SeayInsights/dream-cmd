# Behavior harness, phase 1

Runs one build of the real Dream Command window, drives the features that have a scenario, and records what it saw, so
two runs can be compared. Phase 1 is the inventory, the shared library and the one-build runner. Comparing two builds and
writing the report in plain English are phase 2 and later (plan: Dream Studio docstore `workstreams/behavior-harness/plan.md`).

Windows only. Nothing here changes your own Dream Command data: the harness runs a build made for it, under the identifier
`com.twinrootsllc.dreamcommand.behavior`, and refuses any identifier that does not end in `.behavior`.

## Use

```
npm run behavior:build                      # a release build with the harness identifier (about 30 s when cached)
npm run behavior:run -- --exe src-tauri/target/release/dream-command.exe --out <folder> [--scenarios files,audit] [--sha <commit the build was made from>]
npm run behavior:stability -- --exe ... --out <folder> --runs 20 [--sha ...]
```

`behavior:build` overwrites `src-tauri/target/release/dream-command.exe`. A build made this way carries the harness
identifier and is not the app you use; build it again without `--config` to get the normal one back.

`run` writes `<out>/run.json` and one folder per scenario. `stability` runs the build N times and writes
`<out>/stability.json`: which pieces of evidence or checks differed between runs, and the spread of memory.

A run opens a window on screen for about 15 seconds, uses port 9222 (`--port` to change it) and deletes the harness
identifier's app data and webview profile before and after. It refuses to start if something already answers on the port.

## What it records

For each snapshot of a scenario, of ONE element (`scope`) and not the whole window:

| evidence | what |
|---|---|
| screenshot | PNG of the element, no focus, no animation, no caret |
| text | the element's visible text |
| a11y | the element's accessibility outline (role, name, value) |
| console | what the page logged or threw since the last snapshot |
| calls | the Tauri commands the page called, with arguments and answers, sorted |
| datadir | the app data folder: files, sizes, and hashes for the audit log and gate files |
| memory | private working set of the app's whole process tree, per process role |

Every scenario also records checks (named, pass or fail) and ends with a check that the app and everything it started
is gone.

## What it does NOT cover

- Features without a scenario. `behavior/inventory.json` lists every Tauri command and component folder; a test fails if
  one is missing from it. 6 of its 13 features have a scenario, and `summarize()` lists the 7 that do not (review,
  terminal, audit repair, tasks, dashboard data, connectors, sessions): that is the widest claim any run of this harness can
  make. Counted by `summarize()` on 2026-12-15 against 36 commands and 15 component folders.
- The main view and the sidebar. They show live data from Dream Studio's database (counts, times) that is different
  every run, so recording them could never be reproduced. They are in the inventory as `dashboard-data` with no scenario.
- Memory is a measurement, not a reproduction: it is left out of the stable digest and meant to be compared by
  tolerance against a budget.

## How it works, and why it is built this way

- The page's Tauri bridge (`__TAURI_INTERNALS__.invoke`) is sealed: non-writable and non-configurable, so it cannot be
  wrapped. Commands are logged by wrapping `window.fetch`, because Tauri sends them to `http://ipc.localhost/<command>`.
- Text is drawn in grayscale (`--disable-lcd-text`). With sub-pixel text two runs of one build drew the same words with
  slightly different edge pixels, so screenshots differed between runs.
- Values the app makes up each run (channel ids, the modified time inside a file version) are masked in the evidence;
  the size and content hash stay. The fixture folder has a fixed name so its path is the same in every screenshot.
- The harness has no dependency beyond Node: a CDP client over Node's own WebSocket (`lib/cdp.ts`).
