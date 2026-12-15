# Behavior harness

Runs one build of the real Dream Command window, drives the features that have a scenario, and records what it saw, so
two runs can be compared. Phase 1 is the inventory, the shared library and the one-build runner. Phase 2 (below) builds a
base and a candidate commit, compares them and writes a plain-English report. Narration by a model, a test planner and VM
mode are later phases (plan: Dream Studio docstore `workstreams/behavior-harness/plan.md`).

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

## Comparing two commits (phase 2)

```
npm run behavior:pair   -- --base <ref> --candidate <ref> --out <folder> [--work-root <folder>] [--target-dir <folder>] [--min-free-gb 20]
npm run behavior:replay -- --ref <commit> --out <folder> [--only <defect id>] [--control <compare.json of a commit against itself>]
```

`pair` checks out each commit in a git worktree under the work root (default `%TEMP%\behavior-pair`), installs and builds
each with the harness identifier, runs both through the scenarios, and writes `<out>/compare.json`, `<out>/report.md`
(the same words every time for the same comparison; each list line ends with the evidence file it came from) and
`<out>/pair.json` (disk used). It refuses to start under `--min-free-gb` free, never reuses a folder it did not make, and
removes both worktrees, and any folder git leaves behind, whether the pair worked or not. Each build starts by deleting the
exe an earlier build left in the shared folder, and a build that makes none is an error. Exit 0 when something was compared and
nothing changed, 1 when a feature or a scenario changed, is new or is gone, or a check fails in both builds (two broken runs that fail alike are not a clean pair), 2 when the pair could not be made or nothing was
compared (two runs that recorded nothing agree about nothing).

Both builds compile into one Cargo target folder (`<work-root>\target`, kept between pairs: that is what makes the second
build cheap, and it is the one thing the pair leaves on disk besides the two exes, `<work-root>\base.exe` and
`candidate.exe`; delete the folder to get the space back). The config comes from this checkout, so a commit that predates the
harness can still be built. Each commit gets its own `npm ci`.

Verdicts: per scenario `same`, `changed`, `new` (only the candidate runs it) or `missing` (only the base ran it); per
feature the verdict of its scenario, or `uncovered` when no scenario drives it. An uncovered feature is never reported as
passing. Screenshots are compared by pixel (any difference counts, one colour step included; `--max-diff-pixels`
allows some; `--masks <json>` ignores regions by `<scenario>/<name>`), text, outlines, calls and console exactly, checks by
whether they pass (a check that fails in both builds is listed in the report, not a change and not a pass), and memory
against `memory-budget.json` (the largest reading in 40 recorded runs times 1.25) and not
against the other build; a memory reading with no budget, or with no number in it, is reported as not judged or as changed,
never as within budget. The first 20 of those 40 runs were taken before the memory reading used start times (`ownTree`), so
the audit budget (268 MiB) is about 22% looser than the later 20 alone would give (219); tighten it when more runs are recorded.

`replay` puts back three defects (`lib/defects.ts`), each a small change held to the source by a test, builds the clean commit
beside the changed one, and says whether the comparison sees it. Two of the three really happened (the shell that grew to
5203 px, work order 1edabe29; a Changes panel with no hint, work order 48833317); the third is modelled on what the audit
viewer's chain check was built to guarantee. The recorded result is `docs/measurements/2026-12-15-behavior-replay.json`.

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

- A pair is two builds on one machine. The pixel comparison has been shown to agree with itself (the same commit twice:
  every covered feature `same`, 6 of 13, the other 7 `uncovered`) but not across machines, window sizes or display scaling.
- The replay shows the comparison sees three defects; it does not show it sees a defect in a feature that has no scenario.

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
