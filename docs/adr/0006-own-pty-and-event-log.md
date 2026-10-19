# 0006 — Own the PTYs; persist sessions as an event log

Status: accepted (2026-10-19)

## Context
Several tools use tmux to keep agent sessions alive (Claude Squad and others). tmux is not native to Windows, which is the owner's platform. Another approach (kotgent) treats tmux only as transport and rebuilds state by replaying an append-only event log, so a daemon restart loses nothing. Other projects run their own daemon that owns the PTYs.

## Decision
The session supervisor owns PTYs directly (ConPTY on Windows via a Rust PTY library). Every session writes an append-only event log to SQLite. Session state is rebuilt by replaying the log, and sessions resume by session id.

## Alternatives rejected
- **tmux:** not available natively on Windows; adds a dependency we cannot rely on.
- **Process state only in memory:** a crash or update loses the session.

## Consequences
We take on PTY lifecycle and Windows ConPTY quirks ourselves. A suspended session loses its prompt cache on resume, so the first turn back is slower. Terminal scrollback must be capped for memory.

## Evidence
Project READMEs and blog posts. No source compares these designs for a desktop app, and none covers resuming after the app itself restarts.
