# 0010 — Conversations: you to the orchestrator, with drill-down into agent work

Status: superseded by 0025 (2026-12-22). The owner clarified that a workspace conversation must include multiple agents, rather than center on one orchestrator.

## Context
The owner wants messaging inside Dream Command, modelled on the best parts of Slack, Discord and Teams, "unless someone has already done it". Research (secondary sources, mostly blogs and comparison pages) found no single product that combines them:
- Slack: durable, searchable threads; per-conversation notification control; integrations.
- Discord: lightweight, always-on rooms; weaker search and notification control; threads auto-archive.
- Teams: presence and scheduled meetings next to files and calendar.
- Open-source systems that cover parts: Mattermost (Slack-style), Zulip (topic threads), Matrix/Element (federated, encrypted), Rocket.Chat (broadest, heavier), Stoat/Revolt (Discord-like). For agents: "Agent Chat" puts agents in Slack threads; AgentChatBus is an agent-to-agent bus.

The owner then fixed the scope: **messaging is between the owner and their agents for this project**, in a sleek style.

## Decision
A conversation surface with three levels, all backed by the append-only event log from ADR 0006 (a message is an event; nothing is stored twice):

1. **Operator thread.** The owner talks to the orchestrator. Each input and the orchestrator's replies form a thread. The list is traversable like a channel: unread counts, per-thread notification settings, search.
2. **Work view.** Selecting an orchestrator message opens the work it caused: the work orders and tasks it started, their state, and the dependency order (ADR 0008).
3. **Agent traffic.** Inside the work view, the agent-to-agent messages, tool calls, approvals and outputs for each session, in order.

**Reply in flight.** At levels 2 and 3 the owner can reply to a specific agent inside its running workflow. The reply is a steering message delivered through the session supervisor (ADR 0005) to that agent's session as its next user turn, or as an interrupt where the backend supports it (ADR 0009). It is recorded in the same log, attributed to the owner.

**Approvals are messages.** A request from the approval gate (ADR 0007) appears inline as a card with the decisions the engine offers. The UI renders them verbatim and never decides on its own.

**Presence is session state.** An agent's presence is its session state from the supervisor (running, waiting on approval, idle, suspended, ended), not a heartbeat invented by the UI.

**Borrowed, deliberately:** Slack's threads, unread and notification control; Discord's lightness (no heavy chrome, fast open); Teams' presence idea, applied to agent sessions.

**Out of scope:** multiple human users, voice and video, federation, end-to-end encryption, any server. Those make this a different product and conflict with ADR 0001 and the memory budget in ADR 0002.

## Alternatives rejected
- **Embed an existing chat server (Mattermost, Matrix, Rocket.Chat).** Heavy, built for many humans, and would own a second copy of the data.
- **A plain chat transcript per agent.** Cannot show the orchestrator-to-agent structure the owner asked for.
- **Reverse engineering Slack, Discord or Teams clients.** Their terms reportedly prohibit it (Discord's, per a third-party tracker; Slack's and Teams' were not checked), and the useful knowledge is available legitimately: observed behaviour, their published engineering posts, and the source of the open-source systems above.

## Consequences and risks
- Depends on the session supervisor and the event log existing (milestone 2); this work cannot start before them.
- Steering a running agent may not be supported identically by every backend; the interface must say what each backend can do and fail visibly otherwise.
- Long agent traffic is large; lists must be virtualized and the log queried by thread, to stay inside the memory budget.
- "Sleek" is a requirement without a measure yet. The first work order should include a design brief and a locked set of tokens before building screens.

## Evidence
Web search results and one fetched comparison, 2026-10-19. No primary Discord or Teams documentation was read. Slack's and Discord's architecture write-ups (channel servers and gateways; Rust request coalescing) concern scales this app does not have and informed nothing here.
