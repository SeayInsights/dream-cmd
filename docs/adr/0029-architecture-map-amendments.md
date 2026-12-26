# 0029 — Architecture Map Amendments (0006, 0007, 0009, 0010, 0012)

Status: proposed (2026-12-26).

## Context
Work order `492a38a1` records the current implementation state against earlier accepted ADRs (`0006`, `0007`, `0009`, `0010`, `0012`), since accepted ADRs are not edited directly.

## Amendments
- **ADR 0006 (Own PTY and Event Log):** Implemented in `src-tauri/src/pty/` and `src-tauri/src/supervisor/event_log.rs` (`sessions.db` layout 2 with `threads` / `thread_sessions`, WAL + `synchronous=FULL`, and exclusive `LogLock`).
- **ADR 0007 (Layered Approval Gate):** Implemented in `src-tauri/src/gate/` (`Gate`, `policy.rs`, `inspect.rs`, `store.rs`) with per-agent gate profiles (ADR 0026) and per-agent `tool_rules` (`allow`/`ask`/`deny`) in `agents.db` layout 4.
- **ADR 0009 (Agent Backends on Open Protocols):** Implemented behind `SessionBackend` / `RouterFactory` for Claude (`stream-json`), Codex (`app-server` JSON-RPC), Grok (ACP), and Antigravity (`agy acp`), with MCP/HTTP/OpenAPI tool access via `connections/`.
- **ADR 0010 (Conversations):** Superseded by ADR 0025 (`workspace-conversations`).
- **ADR 0012 (Writes to Dream Studio):** Implemented in `src-tauri/src/commands/ds_write.rs` and `src-tauri/src/commands/board_write.rs` (governed Board writes with stale-view rejection and readback).
