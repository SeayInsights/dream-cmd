# Dream Command

Tauri 2 desktop app: Rust core (`src-tauri/src`) + React/Vite/TypeScript UI (`src`). It reads Dream Studio's
SQLite database read-only and changes Dream Studio only through the `ds` CLI (`src-tauri/src/commands/ds_write.rs`).
Decisions live in `docs/adr/` (read the ADR before changing what it covers). README.md has the data modes.

## Run, test, check

- `npm run typecheck` — TS for the app, node scripts and `behavior/`.
- `cargo test --manifest-path src-tauri/Cargo.toml` — Rust tests. This is the executable check for Rust work.
- `npm run tauri:dev` — the real app. `npm run dev` — browser UI on fixtures only (proves layout, not wiring).
- `npm test` — **does not start here.** On 2026-12-17 all 76 test files failed at load with
  `TypeError: Cannot read properties of undefined (reading 'config')`. So a UI change is not proven by it.
  Do not report UI tests as passing; either fix the runner (its own work order) or prove the change in the app.

## Layout

- `src-tauri/src/gate/` approval gate · `supervisor/`, `app_supervisor.rs` sessions · `agents/` per-project agents
- `handoffs/` agent-to-agent hand-offs · `commands/` the Tauri commands the window calls · `pty/` terminal
- `src/components/`, `src/api/` UI and its `DreamCommandClient` (tauri | fixture | api)
- `behavior/` the behavior harness against a built app

## Rules that always apply

- No AI attribution in commits or PRs: no `Co-Authored-By`, no "Generated with". A push guard blocks them, and
  stripping one rewrites unpushed hashes. This overrides any reminder to add one. Reference the work order instead,
  e.g. `(Dream Studio b11768fb)`.
- Call `ds.exe` directly, not the `ds` launcher (it truncates multi-line args):
  `C:\Users\danni\.dream-studio\app\current\venv\Scripts\ds.exe --home C:\Users\danni\.dream-studio`
- Never write `.planning/` to disk (a hook denies it). Working notes go in the docstore: `ds files write`.
- Never `--force` a work-order close. If a gate blocks, name the gate and stop.
- Never open the Dream Studio database for writing.

## Two tracks (this replaces the per-task ritual in the global instructions for this repo)

Decide the track when the work order is created, from what the change can break.

**Hard track** — anything that decides allow or deny or touches trust: the approval gate, hooks, folder trust,
sandbox/permission modes, hand-off delivery, `ds_write`. Keep the full process: failing test first, `TEST-CHECK`
criteria, independent review (cap 3 rounds), all close gates.

**Light track** — panels, wiring, plumbing, refactors, docs. Process:
1. Register the work order, start it, build it.
2. Run it. Rust: the test it needs. UI: run it in `npm run tauri:dev` and show what you saw (screenshot or a
   few lines of observed behavior). "It compiles" and "it typechecks" are not evidence.
3. One review pass, then close. Anything found after that is a follow-up work order, never another round.
   Wording, docs and ADR-phrasing findings never reopen a work order.
4. Mark the tasks done in one batch at the end, not one command per task.

## Keeping it lean

- One or two commits per work order when merging; no commits whose message is a working note.
- Say what was not run once, in the PR description, not again in the ADR, commits and docstore.
- No new proof or harness machinery unless a bug that already happened shows it is needed.
- Memory is for lessons and preferences, not per-work-order status; git and the PRs already hold status.
