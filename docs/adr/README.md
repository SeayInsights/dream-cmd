# Architecture Decision Records

Each ADR records one decision: the context, what we chose, what we rejected and why, and the consequences.

**Rules**
- One file per decision, numbered `NNNN-short-name.md`.
- Status is `proposed`, `accepted`, or `superseded by NNNN`.
- An accepted ADR is not edited. To change a decision, write a new ADR that supersedes it and update only the old one's status line.
- Work orders cite the ADRs they rely on by number in their description.
- Evidence notes say how strong the sources are. Most research here is secondhand (blogs, READMEs, forum posts); our own measurements outrank it.

| ADR | Decision | Status |
|---|---|---|
| [0001](0001-standalone-and-owned.md) | Standalone and owned; no Fulcrum bridge | accepted |
| [0002](0002-tauri-rust-shell.md) | Tauri 2 + Rust shell with a webview UI | accepted |
| [0003](0003-editor-codemirror-vs-monaco.md) | Editor: CodeMirror 6, chosen by benchmark over Monaco | accepted |
| [0004](0004-worktree-per-task-and-merge-rules.md) | Worktree per task, with serialized merges | accepted |
| [0005](0005-session-supervisor-core-ui-split.md) | Session supervisor as a module with a message boundary | accepted |
| [0006](0006-own-pty-and-event-log.md) | Own the PTYs; persist sessions as an event log | accepted |
| [0007](0007-layered-approval-gate.md) | Layered approval gate owned by Dream Command | accepted |
| [0008](0008-deterministic-dag-scheduling.md) | Deterministic dependency-graph scheduling | accepted |
| [0009](0009-agent-backends-on-open-protocols.md) | Agent backends on open stdio protocols behind one interface | accepted |
| [0010](0010-conversations-operator-to-agents.md) | Conversations: owner to orchestrator with drill-down into agent work | superseded by 0025 |
| [0011](0011-workspace-layout-and-navigation.md) | Workspace layout and navigation: thread tree, members, agent panel | accepted |
| [0012](0012-writes-to-dream-studio-policy-and-context.md) | Writes to Dream Studio; tool policy and Context storage | accepted |
| [0013](0013-terminal-gives-the-webview-a-shell.md) | The terminal gives the webview a shell; the webview's own content is the boundary | proposed |
| [0014](0014-file-access-for-the-tree-and-the-editor.md) | File access for the tree and the editor: the webview reads and writes files in a folder it names | proposed |
| [0015](0015-audit-log-owned-by-dream-command.md) | The audit log is Dream Command's own, hash-chained, and read by an Audit page | proposed |
| [0016](0016-agent-backend-spike.md) | Agent backend spike: what Claude's stream-json mode and Codex's app server measured | proposed |
| [0017](0017-session-supervisor-message-contract-and-log.md) | The session supervisor's message contract and its event log | proposed |
| [0018](0018-claude-backend-over-stream-json.md) | The Claude backend: one long-lived process per session over stream-json | proposed |
| [0019](0019-approval-gate-v1.md) | The approval gate, version 1: profiles and rules in Dream Command's own file, a decision for every request, an audit log the owner can repair | proposed |
| [0020](0020-codex-backend-over-app-server.md) | The Codex backend: one long-lived app-server process per session over JSON-RPC, approvals through the same gate | proposed |
| [0021](0021-agents-per-project.md) | Agents of a project: stored in a file of their own, started as a session on their backend and model | proposed |
| [0022](0022-handoffs-between-agents.md) | Hand-offs between agents: a store of Dream Command's own, reached through tools Dream Command hosts for each session | proposed |
| [0023](0023-connections-and-the-tool-gateway.md) | Connections and the tool gateway: the owner connects MCP servers and APIs, sees their tools, and chooses which tools each agent may use | proposed |
| [0024](0024-timeline-read-contract.md) | Timeline reads source records with provenance | proposed |
| [0025](0025-workspace-conversations.md) | One workspace conversation can include multiple agent sessions without copying their messages | proposed |
| [0026](0026-per-agent-gate-profile-and-record-drift.md) | An agent may name the gate profile its own sessions use | proposed |
| [0027](0027-grok-backend-over-acp.md) | The Grok backend: one long-lived grok agent stdio process per session | proposed |
| [0028](0028-antigravity-backend-over-acp.md) | The Antigravity backend: one long-lived `agy acp` process per session, over ACP JSON-RPC on stdio | proposed |
| [0029](0029-architecture-map-amendments.md) | Architecture map amendments for ADRs 0006, 0007, 0009, 0010, and 0012 | proposed |
| [0030](0030-studio-verified-run-mode.md) | Studio-managed verified run mode over `ds verified-run` interface v2 | proposed |
| [0031](0031-signed-installer-and-in-app-update.md) | Signed installer and in-app update | proposed |

Decided 2026-10-19. Source plan: Dream Studio docstore `workstreams/ide-direction/plan.md`.
