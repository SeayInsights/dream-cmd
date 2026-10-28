# 0012 — Writes to Dream Studio, tool policy and Context storage

Status: accepted (2026-10-21).

## Context
Dream Studio's database is the authority (ADR 0001). Dream Command has so far only read it: the data bridge opens the database read-only, and the README says so. The approved workspace spec needs Dream Command to record things: each agent's tool policy, policy and approval entries for the audit log, threads and messages, and shared Context.

A defect found while planning shows the risk. On 2026-10-21 `ds design-brief create` reported success and returned a brief id, the matching event appeared in Dream Studio's processed-events folder, and `ds spool ingest` reported no failures, yet no row was written to the brief table. In the Dream Studio source read for this record, the create function ignores any error raised while it writes the event. Dream Studio work order 96f43f40 tracks it. Writes that go through event projections can fail without any visible sign, and the reason is not yet known.

## Decision
1. **Write only through Dream Studio.** Dream Command writes to Dream Studio only through Dream Studio's own commands and events, and never with direct SQL. Reads stay direct and read-only.
2. **Confirm every write by reading it back.** A write that cannot be read back is shown to the owner as failed, not as done.
3. **Tool policy and shared Context are Dream Studio tables.** Policy rows record the agent, the project, the capability (read files, edit files, run commands, network, git commit, git push, Dream Studio), the decision (allow, ask or deny) and the scope. Context rows record key, value, project, author and update time. These tables are a Dream Studio change made in the Dream Studio repository, tracked there as work orders.
   Threads and messages are events (ADR 0006) and are written the same way. ADR 0006 says the event log is in SQLite but not which database. **Open:** whether thread and message events live in Dream Studio's database or in a Dream Command database must be decided before the first Conversations work order starts. Until then this ADR commits only to "no direct SQL into Dream Studio".
4. **Audit entries follow ADR 0007.** Policy changes and approval decisions go to the hash-chained, redacted log. Where the chain is stored is settled when the policy tables are designed; it must be readable from Dream Studio.
5. **Deferred:** Vault, Artifacts, scheduled work. Cost and usage come from the Dream Studio back end and Dream Command adds no cost tables.

## Alternatives rejected
- **Direct SQL writes from Dream Command.** They bypass the events and projections that keep the authority consistent.
- **Dream Command's own files for policy and Context.** A second copy of the truth that no other Dream Studio surface can read; it contradicts ADR 0001.
- **Stay read-only and run every change by hand in the CLI.** The owner could not approve, steer or change an agent's tools from the workspace, which is the purpose of the product.

## Consequences and risks
- Until the Dream Studio tables and commands exist, the interface must show policy and Context as unavailable. It must not show invented or fixture values (the honest-data rule).
- Each write path needs a test that creates a record and reads it back, so a silent failure like 96f43f40 is caught here.
- Writing through the command line costs a process start per write. If that is too slow, use Dream Studio's event spool and confirm by reading back. This is not measured yet.
- The README and the bridge's read-only wording must change when the first write lands.
- Enforcement must be proved per backend: a tool set to Deny must be refused and logged (spec SC-002).

## Evidence
The decision follows the owner's answers on 2026-10-21: tool policy and Context are Dream Studio tables, and cost comes from the Dream Studio back end. The `ds design-brief create` behavior was reproduced on 2026-10-21 against this project; its cause is not yet known.
