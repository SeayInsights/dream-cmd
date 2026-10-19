# 0001 — Standalone and owned; no Fulcrum bridge

Status: accepted (2026-10-19)

## Context
The owner works on Fulcrum (a platform plus a local gateway). We reviewed both for ideas. Fulcrum is multi-tenant (Postgres, spaces, RBAC, PAT/JWT) and Python-based; its gateway dials home to the platform. Fulcrum already models its skill library on Dream Studio packs, modes and gates.

## Decision
Dream Command is standalone and belongs to its owner. It does not register with, depend on, or bridge to the Fulcrum platform or gateway. Dream Studio SQLite is the only authority.

## Alternatives rejected
- **Bridge to the Fulcrum gateway as a runtime or client.** Rejected: ownership, and a different authority model (Postgres and multi-user versus local SQLite and single user).
- **Adopt Fulcrum's platform concepts (spaces, RBAC, PAT/JWT).** Rejected: they solve multi-tenant problems we don't have.

## Borrowed ideas (concepts only, reimplemented in Rust)
Interactive approval gate with derived decisions (ADR 0007), capability profiles, a hash-chained redacted audit log, and per-agent skill delivery.

## Consequences
No shared infrastructure to maintain or break. We reimplement the gate and audit ideas ourselves. Fulcrum's `codex app-server` design brief is a useful reference but not a dependency.

## Evidence
Read by a subagent from the main checkouts (specs, ADRs, docstrings). Some Fulcrum specs are Draft or Proposed and may be ahead of the code.
