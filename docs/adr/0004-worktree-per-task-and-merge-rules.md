# 0004 — Worktree per task, with serialized merges

Status: accepted (2026-10-19)

## Context
Every comparable tool we found isolates parallel agents with a git worktree per task: Superset, Emdash, Claude Squad, Vibe Kanban, Agent Orchestrator, Bernstein, and (per third-party sources) the Codex app and Cursor. Worktrees isolate files, not intent. Git can merge cleanly while the code is wrong, for example when one branch changes a function signature and another still calls the old one.

## Decision
- One worktree and branch per work order, created when the work order becomes ready.
- Per-task setup and teardown scripts, because gitignored dependencies such as `node_modules` are not copied into a new worktree. Inject a per-task port to avoid collisions.
- A downstream work order branches from its upstream's merged result, never from another unfinished branch.
- Merges are single-lane and serialized. Coding stays parallel.
- A mechanical pre-merge check runs first: Dream Studio gates, tests and lint.
- No AI conflict resolution. Use a merge driver for lockfiles. Conflicts go to a human.
- Prune stale worktrees and show disk use.

## Alternatives rejected
- **Separate clones per task:** more disk, no benefit over worktrees here.
- **Shared working directory:** agents overwrite each other.
- **Letting a model resolve conflicts:** sources report models dropping peer changes.

## Consequences
Disk use grows with many worktrees (Vibe Kanban users report this). Setup scripts become part of each project's config.

## Evidence
Third-party guides and project pages; no controlled study. `ds work-order merge-check` (verified 2026-10-19 from `core/gates/merge_readiness.py`) reads a work order's own review verdict and reports it. It does not block a merge; passing a non-green verdict needs `--override REASON`, which records a `gate.bypassed` event. It finds the work order from a branch named `wo-<shortid>` or containing the full UUID, so cockpit branches must follow that naming. Dream Command's single-lane merge step must itself refuse a non-green result, since merge-check will not.
