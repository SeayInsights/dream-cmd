# 0024 — Timeline reads source records with provenance

Status: proposed (2026-12-21)

## Context

The five-workspace UI milestone needs a Timeline for investigation and planning, across one project or all projects. A list of recent activity would omit dependencies, source identity, recorded time, and the distinction between what happened and what is merely due. Dream Command already reads Dream Studio's SQLite authority without writing it (ADR 0001). Its session supervisor and approval audit are separate local stores (ADRs 0006, 0015, 0017).

Source inspection on 2026-12-21 found:

| Source | What it can establish | Limit |
|---|---|---|
| Dream Studio `business_canonical_events` | Actual business event ID, type, occurrence and ingestion times, project, milestone, work order, task, correlation ID | The payload may contain arbitrary text; a missing project ID can sometimes be resolved through its task or work order. |
| Dream Studio `business_milestones` | Current due date and title | A due date is a planned calendar marker, not proof of completion or a time-of-day deadline. No Dream Command milestone currently has a due date. |
| Dream Studio work order and task read models | Current titles and relationship IDs | They are labels for source events, not a second history. |
| Dream Studio `ai_canonical_events` and derived `execution_events` | Agent and tool telemetry | The latter is built from canonical events; including both without an identity rule would double-count activity. |
| Dream Command session event log | Ordered agent session events, replayed by session ID | It has no authoritative project-scoped Timeline reader yet. A session's folder is not a stable project key. |
| Dream Command approval audit | Actual local approval decisions | Dream Studio's current approvals facade is empty; a blocked work order is not an approval request. |
| Git and workflow definitions | Repository history and workflow structure | Git needs an explicitly selected repository and revision range; a definition is not an execution schedule. |

## Decision

Expose `/api/dream-command/timeline/v1` through the shared `DreamCommandClient.getTimeline` interface. The Tauri implementation reads Dream Studio directly and the future web adapter uses the same typed response. Fixture mode returns no fabricated records and says live Timeline data is unavailable.

A record carries its stable source ID, source table, record type, temporal kind (`actual` or `planned`), occurrence time, project/milestone/work-order/task links, correlation ID, and current subject title where available. Actual records also carry ingestion time. Raw event payloads stay with their owning source. A planned milestone marker has ID `milestone_due:<id>` and `timePrecision: day` when the stored value is date-only, so the UI cannot claim a midnight deadline. A due time without a zone is omitted rather than presented as an exact instant. There is no estimated record until an authoritative estimate source exists.

The query takes an optional project ID (omission means all projects, including unscoped events), inclusive `from` and exclusive `to` RFC 3339 instants, a descending cursor, and a page limit of 1–500. The cursor uses occurrence instant, original timestamp and stable ID to avoid losing events with the same time. Pages are live reads, not a frozen snapshot; a refresh is needed to see records newly ingested above the current cursor. Source availability is returned with every page. Invalid project IDs, times and limits fail explicitly.

The first read implementation joins canonical business events to current read models for labels and emits current milestone due markers. The Timeline workspace can build an actual execution span only when it has recorded start and end events. It must leave missing schedule, forecast, cost and correlation data visibly absent.

## Consequences

- The same source record can be inspected in Event Flow, Event Log and Gantt without three independent stores.
- The read stays bounded and read-only. Project and time filters are applied in SQLite; the response is capped at 500 records per page.
- Session, approval, git, workflow and estimate coverage is explicitly marked `not_connected`; later adapters can add them without reinterpreting these records or inventing events.
- Current titles can change after an event occurred. The event ID, type and times remain source facts, while `subjectTitle` is only a present-day label.

Evidence: Dream Studio table schemas and scoped event types were inspected read-only on 2026-12-21; the Tauri command's in-memory source test and the client contract tests exercise the implemented path. This does not establish a live, fully populated schedule or an agent-to-project correlation.
