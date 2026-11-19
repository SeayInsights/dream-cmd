# Dream Command

Dream Command is a lightweight desktop workspace for running AI-assisted work against Dream Studio.
It is a Tauri 2 app: a Rust core with a React/Vite/TypeScript UI.

Dream Studio's SQLite database (`~/.dream-studio/state/studio.db`) is the canonical authority.
Dream Command reads it through the Rust core and **only ever opens it read-only**; a write through the
bridge fails at the SQLite layer. Changes to Dream Studio go through the `ds` CLI, never through this app's
database connection. The Rust core has one path for such a change (`src-tauri/src/commands/ds_write.rs`): it runs a
`ds` command and counts the write as done only when a read-only read of the database shows it, and any other outcome is
reported as a failure. Nothing in the interface can start it yet.

## Data modes

The UI talks to a `DreamCommandClient`. Which implementation it uses:

- **Tauri** (default inside the desktop app): calls the Rust commands and reads live Dream Studio data.
- **Fixture** (default in a plain browser): representative sample payloads, no database.
- **API**: an HTTP facade, for a future remote setup. Set `VITE_DREAM_COMMAND_DATA_MODE=api`.

Override with `VITE_DREAM_COMMAND_DATA_MODE=tauri|fixture|api`.

## Develop

```
npm install
npm run tauri:dev    # desktop app
npm run dev          # browser UI on fixtures
npm test             # UI tests
cargo test --manifest-path src-tauri/Cargo.toml   # Rust tests
```

## Scope today

An operator dashboard over Dream Studio (read-only), with a workspace beside it: the Files button opens a folder's
file tree and editor, its changed files with their diffs, a Review tab that shows what each worktree's branch committed that a base lacks, file by file (read-only, and not a merge), and a terminal; the Tasks button lists the selected project's open work orders in dependency order, as Dream Studio stores them; the Audit button shows Dream Command's own hash-chained audit log and says whether its chain holds (nothing writes to it yet, so it is empty); the Connectors button lists the adapters in Dream
Studio's profiles, with a state Dream Command derives from them, not a live one. The sidebar's threads and members are empty until the conversation store and the session supervisor
exist. Not yet built: agent sessions, threads, approvals, credential handling. They are planned in the ADRs and the
milestone "Workspace Core".

## Memory

The budget (ADR 0002: under about 600 MB across all processes with a project open) was measured on 2026-10-30; the result and what it does not cover are in [ADR 0002](docs/adr/0002-tauri-rust-shell.md). To measure again on Windows: `npx tauri build --no-bundle`, then `node scripts/measure-workspace-memory.mjs --project <folder> --out <directory>`. `node scripts/measure-memory.mjs --pid <pid>` measures any running process tree on its own.

## Decisions

Architecture decisions and the reasons for them are in [docs/adr](docs/adr/README.md).
