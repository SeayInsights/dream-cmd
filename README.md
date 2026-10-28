# Dream Command

Dream Command is a lightweight desktop workspace for running AI-assisted work against Dream Studio.
It is a Tauri 2 app: a Rust core with a React/Vite/TypeScript UI.

Dream Studio's SQLite database (`~/.dream-studio/state/studio.db`) is the canonical authority.
Dream Command reads it through the Rust core and **only ever opens it read-only**; a write through the
bridge fails at the SQLite layer. Changes to Dream Studio go through the `ds` CLI, never through this app's
database connection.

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

Read-only operator shell. Not yet built: terminal, editor, git panel, agent sessions, approvals, credential
handling. They are planned in the milestone "Workspace Core" and the ADRs.

## Decisions

Architecture decisions and the reasons for them are in [docs/adr](docs/adr/README.md).
