# 0025 — Workspace conversations across agent sessions

Status: proposed (2026-12-22). Supersedes ADR 0010's orchestrator-centered thread model. The store and interface work orders must test the decisions before this becomes accepted.

## Context

The owner wants to open a conversation for a workspace and communicate with any of its agents inside it. The current Sessions screen instead starts or selects one provider-backed process session at a time. ADR 0017 already decided that Dream Command's own `sessions.db` holds the append-only supervisor events; ADR 0021 owns the agent roster in `agents.db`, and ADR 0022 owns hand-offs in `handoffs.db`. ADR 0013 is already the terminal decision, so the old work-order title's proposed ADR number cannot be reused.

Dream Command must continue to run without Dream Studio. When Dream Studio is available, its project, milestone, work-order and task records remain its authority. A conversation can refer to them but must not copy them into a second registry.

## Decision

1. **A workspace conversation is a thread, not a provider session.** A thread has an app-owned id, title, creation time, and one canonical workspace folder. The owner may create several threads for that folder. Its participants are zero or more existing supervisor sessions, each still running its own registered agent on that agent's provider and model. The thread does not change a session's backend or merge process state.
2. **Keep message bodies in the existing supervisor event log.** Version the `sessions.db` layout and add thread metadata plus a membership table in that same file. A membership links one `session_id` to one `thread_id` and records the global event id after which that session's events appear in the thread. The current `events.id` is the commit-ordered key across sessions because event inserts and membership writes take SQLite's single writer lock before allocating or reading that id, and hold it until commit. A bounded thread read joins memberships to events, orders by `events.id`, and pages after that id. It stores no second copy of `message_sent`, `agent_text`, approval or turn events. The existing `(session_id, seq)` remains the identity within a session.
3. **Attach safely.** A new agent session may join a thread before its first owner message. An existing session may be attached only by an explicit owner action, only when its canonical folder matches, and only from the point of attachment forward; its earlier transcript stays in the legacy session view. `UNIQUE(session_id)` on membership prevents a session from joining two threads; attachment reads the current maximum event id and inserts the membership in one immediate transaction. A failed attachment leaves the session and its log intact and visible as a legacy session. Migration from the current layout creates the new tables and advances the layout version in one transaction, preserving all old events; an unknown newer layout is refused before any write.
4. **Address each owner message explicitly.** The owner chooses a registered agent participant for a message. The app uses that agent's existing session or starts it through the current supervisor and then records the message through the supervisor before saying it was sent. The first version has one recipient per message and no implicit broadcast. Replies from any attached agent appear in the same thread, attributed to that agent. A busy or approval-waiting session cannot silently take another turn; the UI states why sending must wait or offers the supervisor's explicit interrupt action. Draft text stays in the UI until the send is confirmed.
5. **Show related work without inventing causality.** Agent-to-agent hand-offs remain in the hand-off store. The thread may show a hand-off as its own traffic only when an explicit thread reference is recorded with the hand-off; otherwise it may show project traffic clearly labelled as unlinked. Dream Studio work orders and tasks are optional read-only links by their canonical ids. Folder or agent-name similarity is not proof that a task or hand-off came from a thread.
6. **Preserve the existing session path.** Old provider sessions are not auto-imported into threads. The current per-session transcript and controls remain available while the thread view is introduced. New threads use the selected workspace folder; changing the selected project changes the active folder only after that folder opens, as the project-switch flow already requires. A thread stays bound to its original folder. Each send and thread command rechecks the folder's trust and the caller's folder scope; a previously valid selection is not permanent authorization.

## Limits and validation

- Thread pages are bounded (initially at most 200 events); the UI loads older pages on demand and keeps only a bounded window rendered. Live updates use the supervisor's existing event stream, then catch up by global event id after reconnecting.
- Membership and event reads are project-folder scoped. The backend validates canonical paths and session identity; the webview cannot assign a session to another folder by naming an id.
- The message-store work order must test migration from an existing v1 session log, unknown-layout refusal, cross-folder attachment refusal (including equivalent path spellings), exact global ordering and pagination, unique membership, atomic attachment boundaries, and no duplicate message rows. Adversarial cases include `thread_read_does_not_skip_late_committed_lower_id`, `migration_v1_to_v2_is_atomic_under_injected_crash`, `membership_session_id_unique_constraint_rejects_second_thread`, `attach_boundary_is_max_event_id_in_same_transaction`, and `attach_rejects_session_from_different_folder_with_equivalent_path_spellings`. The command layer must test `thread_send_rechecks_folder_trust_each_time` and `thread_commands_reject_ids_outside_folder_scope`. The thread UI work order must test switching agents without losing the thread or a draft.
- This ADR describes the intended model. It does not claim that threads, membership, hand-off linkage or the shared screen have been implemented yet.

## Alternatives considered

- **Use the current per-agent session as the workspace conversation.** It has one backend and one agent identity, so changing agents would misattribute messages or create a separate chat.
- **Copy every message into a thread-message table.** It would create two authorities for the same text and require reconciliation after a partial write.
- **Put conversation authority in Dream Studio.** Dream Command's native sessions must work when Dream Studio is absent; ADR 0017 already assigns their log to Dream Command.
- **Infer thread membership from folder and timestamp.** Several threads can share a folder, and a session may contain earlier unrelated work. An explicit membership and attachment boundary are necessary.

## Evidence

This decision reconciles the owner's 2026-12-22 clarification with the current `SessionsPanel`, `supervisor/event_log.rs`, ADRs 0010, 0017, 0021 and 0022. No shared-thread prototype or native app test has yet verified it.
