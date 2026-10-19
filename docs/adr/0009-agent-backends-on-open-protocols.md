# 0009 — Agent backends on open stdio protocols behind one interface

Status: accepted (2026-10-19)

## Context
Starting a fresh CLI process every turn is slow, and this machine runs heavy startup hooks. Options found:
- **Claude:** a long-lived `claude -p --input-format stream-json --output-format stream-json --verbose` process; each user turn is one JSON line. The Agent SDK docs call streaming input the preferred mode (queued messages, interrupts, permission requests, hooks).
- **Codex:** `codex app-server`, JSON-RPC over stdio (`initialize`, threads, `turn/start`, streamed items, `turn/interrupt`, approvals as server requests). Schema is described as unstable. Installed here: codex-cli 0.154.0.
- **ACP (Agent Client Protocol):** JSON-RPC over stdio with adapters for Claude (Zed's SDK adapter) and Codex (`codex-acp`) and many other agents. A Rust crate exists; `session/prompt` semantics differ between 0.14 and 2.0.
- **Direct API with own key:** fastest, but loses the CLI's tool harness and the subscription login.

Products come and go (Crystal deprecated, Vibe Kanban's company shut down); protocols last longer.

## Decision
Define one internal `SessionBackend` interface with three backends: Claude stream-json, Codex app-server, and ACP (added later, with the crate version pinned). The approval gate (ADR 0007) sits above the interface so behavior is identical across agents. CLI-in-a-terminal remains a fallback. Never store vendor OAuth tokens; each CLI handles its own login.

## Spike before committing (first week of milestone 2)
Measure per-backend latency and memory; test whether session hooks run in stream-json mode (a third-party guide says they do not run in `--print` mode, and Dream Studio relies on hooks); check Codex daemon stability.

## Consequences
Warm sessions cost memory (four Claude CLI processes measured about 2.2 GB), so cap warm sessions and suspend idle ones.

## Evidence
Agent SDK docs, Zed docs, mirrors of the Codex app-server README (not the official source), and local `--help` output. Verify against the openai/codex repo before coding.
