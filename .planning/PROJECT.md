# Dream Command — Scoped 2026-05-16

## Project ID
a4befdce-bfb6-40ed-9e83-ace93edac44b

## What we're building
Dream Command is a Tauri desktop application that serves as the central AI operations hub for any Dream Studio user. Instead of opening Claude, Codex, Cursor, or any other AI tool individually, the user opens Dream Command — it consults Dream Studio's knowledge (skills, workflows, gotchas, memories in SQLite) to determine the best AI adapter for each task, dispatches the command directly to that adapter, and writes the outcome back to Dream Studio's SQLite. Dream Studio is AI-agnostic; Dream Command exposes that by letting any user route work to whatever AI they have installed. The existing `dream-cmd/` codebase has API types, fixture/real clients, and a React + Vite + TypeScript foundation — no Tauri shell or UI components yet.

## Milestones

### Milestone 1 — Shell + Intelligence Foundation (active)
`5c93d6c8-87ff-4e6b-807a-7d5b7f137aff`

The Tauri desktop app launches, reads Dream Studio SQLite (adapter registry, available skills and workflows per adapter), and surfaces the routing landscape: what AIs are installed, what each can do, and what Dream Studio knowledge is available.

Work orders:
1. [Wire Tauri shell into Vite project] (infrastructure) — `src-tauri/`
   - Task 1: Add @tauri-apps/cli and initialize src-tauri/ scaffolding
   - Task 2: Configure tauri.conf.json with Dream Command identity and window settings
   - Task 3: Update vite.config.ts for Tauri compatibility
   - Task 4: Add filesystem read capability for Dream Studio SQLite path
   - Task 5: Add tauri:dev and tauri:build npm scripts and verify launch

2. [Build Dream Studio SQLite data bridge] (api_endpoint) — `src-tauri/src/commands/`
   Depends on: WO1

3. [Build adapter capability card] (ui_component) — `src/components/AdapterCard/`
   Depends on: WO2

4. [Build intelligence foundation dashboard] (ui_page) — `src/pages/Dashboard/`
   Depends on: WO3

---

### Milestone 2 — Command Routing + Execution (sketch)
`7de6dc6d-bdd8-41b8-bc48-73085626c8d8`

User issues a command; Dream Command evaluates it against Dream Studio's skill/workflow registry, selects the best adapter, dispatches to it, and writes the outcome back to Dream Studio SQLite. Depends on: milestone 1.

Work orders (sketches — decompose when milestone 1 closes):
- Build command input interface (ui_component) — `src/components/CommandInput/`
- Build routing decision engine (api_endpoint) — `src-tauri/src/commands/routing/`
- Wire command dispatch to adapter CLIs (api_endpoint) — `src-tauri/src/adapters/`
- Write routing outcome to Dream Studio SQLite (data_pipeline) — `src-tauri/src/memory/`

---

### Milestone 3 — Multi-Step Workflow Orchestration (sketch)
`a90b322c-be23-457d-b465-4054b1a4be7f`

Dream Command coordinates multi-step work across adapters per Dream Studio workflow definitions, with output from each step feeding the next. Depends on: milestone 2.

Work orders (sketches — decompose when milestone 2 closes):
- Build workflow step coordinator (api_endpoint) — `src-tauri/src/workflow/`
- Build workflow progress page (ui_page) — `src/pages/Workflow/`
- Build inter-step output handoff (data_pipeline) — `src-tauri/src/pipeline/`

---

### Milestone 4 — Packaging and Distribution (sketch)
`b11f6997-ea00-4776-a045-8ab943575237`

Installable by a new user with zero manual setup: auto-detects Dream Studio and installed AI adapters, configures the adapter registry on first run, produces a signed distributable. Depends on: milestone 3.

Work orders (sketches — decompose when milestone 3 closes):
- Build first-run adapter detection (saas_feature) — `src-tauri/src/onboarding/`
- Build onboarding UI (ui_page) — `src/pages/Onboarding/`
- Configure Tauri signing and build pipeline (deployment) — `src-tauri/tauri.conf.json, .github/workflows/`

---

## Constraints
- Tauri + Rust desktop app (native launch, clean separation from localhost analytics dashboard)
- React + Vite + TypeScript frontend (existing codebase in dream-cmd/)
- Must read from Dream Studio's local SQLite at `~/.dream-studio/state/studio.db`
- Distributable — others can install and run against their own Dream Studio instance
- AI-agnostic — must support any installed adapter (Claude CLI, Codex, Cursor, Copilot, local models)

## Next step
Run: `ds project next a4befdce-bfb6-40ed-9e83-ace93edac44b`
