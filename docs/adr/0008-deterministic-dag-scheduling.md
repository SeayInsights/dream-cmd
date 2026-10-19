# 0008 — Deterministic dependency-graph scheduling

Status: accepted (2026-10-19)

## Context
Dream Studio already stores work-order dependencies (`work_order_dependencies`; CLI `add-dep`, `remove-dep`, `set-order`, `next`, `block`, `unblock`). Bernstein schedules deterministically and spends no LLM tokens on coordination. Vibe Kanban's strict task dependencies are described as not clearly supported. Fulcrum's tasks are a simple list with no dependencies.

## Decision
The cockpit presents work orders as a dependency graph. A work order is ready only when everything it depends on is closed. A deterministic scheduler starts ready work orders up to a configurable concurrency cap. Waiting work orders stay visible as blocked. Closing runs the real Dream Studio gates.

## Alternatives rejected
- **Kanban board without dependencies:** cannot express "wait for X".
- **LLM-driven coordination:** costs tokens and is non-deterministic.

## Consequences
The graph is only as good as the declared dependencies. Dependent work needs the merge rules in ADR 0004.

## Verification (2026-10-19)
Confirmed in Dream Studio source (`core/projects/queries.py`, `core/work_orders/start_brief.py`, `runtime/lib/enforcement.py`): `ds work-order next` excludes any work order that has a declared dependency whose status is not `closed`, and `ds work-order start` hard-gates on the same count. Milestone order is advisory only. A runtime call returned a work order with no dependencies, which is consistent with this but is not a negative test; we have not yet created a blocked work order to watch it get refused.

Caveats found:
- A **cancelled or deleted** dependency never counts as closed, so it blocks its dependents forever. Retire a dependency by closing it, or remove the edge with `remove-dep`.
- **No declared dependencies does not mean independent.** Most work orders declare none (the source notes 88 edges across 481 sequenced work orders).

## Evidence
Dream Studio schema and CLI read directly (94 dependency rows exist today); competitor details from the Augment Code orchestrator survey.
