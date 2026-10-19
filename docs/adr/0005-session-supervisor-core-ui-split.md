# 0005 — Session supervisor as a module with a message boundary

Status: accepted (2026-10-19)

## Context
OpenCode describes itself as a server with a built-in TUI client. Superset moved its core into a headless server so desktop, web and mobile can all be clients. A core separate from the UI lets sessions survive closing the window and makes remote access possible later.

## Decision
Build a Rust session supervisor that owns PTYs and agent processes. The UI talks to it only through serializable messages: commands in, events out, serde types from day one. It runs in-process first and can become a separate daemon later without changing the message shapes. Add a loopback test transport early so the boundary cannot quietly leak Rust-internal state.

## Alternatives rejected
- **Single process with UI-coupled state:** simplest now, expensive to split later and agents die with the window.
- **Separate daemon from day one:** pays the IPC, versioning and security cost before it is needed.

## Consequences and risks
- The message contract becomes an API and must be versioned.
- Once separate, the UI and daemon can run different versions, and an update can occur mid-session.
- A daemon needs an authenticated local channel (named pipe with permissions, or loopback with a token).
- Biggest risk is premature abstraction; keep the first version small.

## Evidence
OpenCode docs and a Superset launch post. No source evaluates the long-term cost of the split; the risks above are our own analysis.
