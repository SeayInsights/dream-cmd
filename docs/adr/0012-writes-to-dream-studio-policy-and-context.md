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
- Writing through the command line costs a process start per write, and the cost was measured on 2026-11-19 (see "Built so far"). If it proves too slow for a write the owner waits on, use Dream Studio's event spool and confirm by reading back.
- The README and the bridge's read-only wording must change when the first write lands.
- Enforcement must be proved per backend: a tool set to Deny must be refused and logged (spec SC-002).

## Built so far: the write path (work order 8ea9c051)
`src-tauri/src/commands/ds_write.rs` is the single path of decision 1 and 2, and nothing else in the app starts `ds`. It is a Rust function, `write_confirmed`, and not a Tauri command: nothing the webview sends reaches it, because it starts a program and the webview must not choose which program or which arguments. The first write the webview can ask for will be its own typed command that builds the arguments in Rust from values it checks; `src/config.test.ts` holds the module to this.
- **How a write runs.** The program is `ds` inside Dream Studio's own installation (`~/.dream-studio/app/current/venv`), never whatever is first on the PATH, started as `ds --home <home> <the caller's arguments>` with each argument its own argument and no shell, stdin closed, a time limit of 30 seconds that ends `ds` and everything it started, and output read to the end but kept to 64 KiB so `ds` is never blocked on a full pipe.
- **When it is done.** Only when `ds` exited with 0 **and** the caller's read-back, a read-only read of Dream Studio's database, shows the write (`row_exists` is the common read-back; it opens the database through the read-only bridge). A read is repeated for up to 3 seconds when it does not show the write yet. A command that failed is never read back, because what it would find is an earlier record.
- **Every other outcome is a failure that says which**: Dream Studio's command line is missing; the write was not started; `ds` refused it (with what it said); `ds` did not finish and was ended (it may or may not have written); `ds` reported success and the read-back found nothing (the defect 96f43f40 case, with what `ds` claimed in the message); the read-back itself could not be read.
- **Tested** with a stand-in `ds` the test compiles (`src-tauri/tests/ds_write.rs`): the lying command, the failing command, a read-back that lags, a read-back that errors, a command that hangs and leaves a helper running, a flood of output, a pipe held open after exit, arguments with quotes, `$(...)`, `;` and non-ASCII text, and a Dream Studio that is not there. The lying command is a stand-in: the real `ds design-brief create` of 2026-10-21 was not run again here.
- **Cost, measured** with the real Dream Studio in a throwaway home (`cargo test --test ds_write -- --ignored --nocapture`, 10 writes of `ds files write` with a 1 ms read-back each): the command took 463 to 1305 ms (median 515 ms) on this machine, and every write was confirmed at the first read. A cold first call took about 2.5 s from a shell. The cost is Python starting, not the write. The event spool is not needed for a write the owner triggers by hand; it stays the fallback for bursts.
- **Not done.** No typed write exists yet (tool policy and shared Context need the Dream Studio tables, work order 4b83b742, which this work order no longer waits for); a multi-line argument is not special-cased: the `ds` launcher on the PATH truncates one (an earlier finding), but the venv program this path starts wrote and read back a content with two lines, double quotes, `$(x)` and non-ASCII text unchanged when it was run once by hand from Python (not by a test), and a read-back would catch a truncated write anyway; and nothing yet shows the owner a failed write.

## Evidence
The decision follows the owner's answers on 2026-10-21: tool policy and Context are Dream Studio tables, and cost comes from the Dream Studio back end. The `ds design-brief create` behavior was reproduced on 2026-10-21 against this project; its cause is not yet known.
