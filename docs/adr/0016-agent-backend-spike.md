# 0016 — Agent backend spike: what Claude's stream-json mode and Codex's app server measured

Status: proposed (2026-11-19).

## Context
ADR 0009 chose long-lived stdio backends (Claude over `stream-json`, Codex over `app-server`) and committed to a spike before building on them: per-backend latency and memory, whether hooks run in stream-json mode (a third-party guide said they do not run in `--print` mode, and Dream Studio relies on hooks), and whether the Codex server stays stable. Work order 8245b799 is that spike. The plan allowed a week; **this is a bounded measurement, not the week**: a few runs of a few turns each and one 30-minute Codex session. What it did not measure is listed below, and is part of the result.

## Method
`scripts/measure-agent-backends.mjs` starts the real CLIs the way a session supervisor would and records every run in `docs/measurements/2026-11-19-agent-backends.json` (the raw runs, with the versions and the names of the variables it removed). Claude 2.1.322 (Claude Code) and codex-cli 0.154.0, Node v26.7.0, on the owner's Windows 11 machine, on the owner's accounts.
- **Each turn is one word** ("Reply with exactly the one word: OK") on the cheapest setting each CLI offers (Claude's `haiku` alias; Codex's reasoning effort `low`), so the figures are for the start and the round trip, not for work. The first turn of a Claude session cost between 0.2 and 0.4 cents, as the CLI reports it.
- **Throwaway sessions:** Claude with `--no-session-persistence`, Codex with an `ephemeral` thread, each in a new empty folder, so no transcript and no Codex thread is left. Two things are left or were: rows in Codex's own log database (the review of this record counted 207), and an empty folder per run that Claude makes for its working directory under `~/.claude/projects` (the first runs left nine, removed by hand; the script now removes its own).
- **Codex is started as the native `codex.exe`** the npm package contains, not through the `codex.cmd` shim, which adds a node wrapper process; starting it through the shim was not measured here.
- **The child's environment** is the parent's without the 16 variables that begin with `CLAUDE` (this run was started from inside a Claude Code session, which sets them; a child that inherits them behaves as a child of that session). The names are in the record.
- **Times** are milliseconds from the start of the process, or from sending the turn, to the first text and to the end of the turn, on the machine's clock, network included. **Memory** is the private working set summed over the CLI and every process below it, by the tools of work order c419f691, read when a session is idle. For Claude the "2 processes" are `claude.exe` and the `conhost.exe` Windows gives it.
- Each cell is the lowest, middle and highest of the runs (for the warm cells, of the six warm turns of the three runs; the middle of an even count is the mean of the middle two). Three runs of each setting: a spread, not a distribution. The machine's other load was not recorded, and the vendors' latency varies. **The record keeps the runs that completed**: the first three Codex runs (the owner's configured model was refused and each waited out its timeout because the script did not yet notice a failed turn), the Codex runs made with `mcp_servers={}` (which did not disable the servers), the first batch of Claude runs (replaced by the batch here, made with the final script), and the probe runs made while the script was written.

## Results

### Claude over stream-json
Times in ms (lowest / middle / highest); "init" is from the start of the process to the first `system` `init` event; "cold" is from the start of the process to the first text; "warm" is the second and third turns of a session, from sending to the first text, and "warm end of turn" is from sending to the end of the turn; memory is after those turns.

| settings | runs | start to init | cold first token | warm first token | warm end of turn | memory (MiB) | processes |
|---|---|---|---|---|---|---|---|
| isolated (no user settings, hooks or MCP servers) | 3 | 346 / 363 / 366 | 1072 / 1173 / 1179 | 630 / 684 / 713 | 643 / 693 / 724 | 160.4 / 161.7 / 162.0 | 2 |
| the owner's own settings, every hook switched off | 3 | 483 / 510 / 521 | 1118 / 1120 / 1280 | 568 / 636 / 823 | 575 / 650 / 835 | 180.7 / 181.6 / 182.8 | 2 |
| the owner's own settings, hooks as they are | 3 | 1270 / 1321 / 1514 | 2042 / 2072 / 2271 | 1292 / 1416 / 1870 | 3178 / 3362 / 4652 | 180.0 / 181.0 / 181.4 | 2 |

The owner's hooks account for most of the difference: against the same settings with every hook switched off they add about 952 ms to the cold first token, about 780 ms to a warm first token, and about 2713 ms to the end of a warm turn (differences of middle values; the end of a turn is later than its first text only with the hooks on, so some hook runs after the reply, perhaps the Stop hooks: which one was not separated out). The slowest cold turn with the owner's hooks took 31209 ms to end, and the record keeps it. The owner's other settings (plugins, commands, MCP configuration) added no measurable time to the first text: -52 ms cold and -48 ms warm against isolated, inside the spread between runs, and about 20 MiB of memory. They did make Claude report ready later: start to init is about 148 ms later than isolated, and the ranges do not overlap, but that time is not added to the first text. The record has no hook events for the runs with the owner's hooks (the CLI reported none); that those hooks ran is shown by the timing and by the runs with them switched off, not by an event. An earlier batch of the isolated and the owner's-settings runs, replaced by this one when the script changed and not kept in the record, gave cold first tokens of 965 / 974 / 989 and 1767 / 1836 / 1862 ms: differences of a fraction of a second between batches measured at different times are not distinguishable from noise. In every run the process ended by itself when its input was closed, in under a second.

### Hooks in stream-json mode
A settings file gave Claude a hook for each of `SessionStart`, `UserPromptSubmit`, `PreToolUse`, `PostToolUse` and `Stop`, each writing a line when it ran; the turn asked for one `Bash` command, and in both scenarios the model did attempt the tool. In the second scenario the `PreToolUse` hook answered with `permissionDecision: "deny"`. One run of each scenario.

| scenario | hooks that ran | the tool ran | the tool result was an error |
|---|---|---|---|
| allow | PostToolUse, PreToolUse, SessionStart, Stop, UserPromptSubmit | yes | no |
| deny | PreToolUse, SessionStart, Stop, UserPromptSubmit | no | yes |

### Codex over `codex app-server`
Times in ms (lowest / middle / highest). "cold first token" is from the start of the process, through `initialize` and `thread/start`, to the first text of the first turn; "warm" is the second and third turns. Model `gpt-6-astra` (the account's default), effort `low`.

| MCP servers | runs | initialize | thread/start | cold first token | warm first token | memory (MiB) | processes | the owner's 12 MCP servers |
|---|---|---|---|---|---|---|---|---|
| no MCP servers | 3 | 64 / 66 / 75 | 168 / 183 / 186 | 3104 / 3703 / 4634 | 1647 / 2410 / 3490 | 71.3 / 71.5 / 77.7 | 2 | 1 ready, 0 failed |
| the owner's MCP servers | 3 | 68 / 69 / 71 | 182 / 187 / 188 | 4983 / 5617 / 6491 | 1720 / 2010 / 4185 | 437.1 / 439.3 / 448.5 | 10 | 9 ready, 4 failed |

The last column counts what the server reported as started, which includes Codex's own `codex_apps`; the other 12 are the owner's. The ones that failed to start: cloudflare-mcp, dream-studio, github, magic.

### Codex over half an hour
One session, `--mcp none`, model `gpt-6-astra`: a turn every 120 seconds for 30 minutes, memory read about every 30 seconds.

| | |
|---|---|
| minutes the session ran | 30 |
| turns sent (one every 120 seconds) | 15 |
| turns that failed | 0 |
| server still running at the end | yes |
| first token per turn, ms (lowest / middle / highest) | 1528 / 2563 / 6592 |
| memory samples taken | 73 |
| memory after the first two minutes, MiB (lowest / middle / highest) | 48.9 / 56.7 / 58.8 |
| memory at the last sample, MiB | 49.8 |
| highest memory at any sample, MiB (all in the first two minutes) | 126.6 |

Idle memory **rose**: from 48.9 MiB just after the first two minutes to 58.8 MiB at minute 29.6, about 0.19 MiB a minute by a straight-line fit over those samples, flattening as it went. The last sample, taken at 30.1 minutes, was 49.8 MiB, 9.0 MiB lower than the one before it, for a reason that was not investigated.

## What it shows
1. **Both backends work as ADR 0009 assumed.** Claude's long-lived stream-json process answers a second turn in well under a second and stays at about 161.7 MiB idle (isolated). Codex's protocol was checked against the installed CLI's own generated schema (`codex app-server generate-json-schema`: `initialize`, `thread/start`, `turn/start`, the `turn/*`, `item/*` and `hook/*` notifications, and server requests for approvals such as `item/commandExecution/requestApproval`), not against a mirror of its README, as ADR 0009 asked.
2. **Hooks do run in Claude's stream-json mode.** All five fired, and a `PreToolUse` hook that denies stops the tool from running: the tool never ran and the result came back as an error. That is a working way to enforce a Deny on Claude (ADR 0007), shown once, and it contradicts the third-party guide for this version in this mode.
3. **The owner's own hooks are a real part of latency**, and more of it at the end of a turn than at the start: about 952 ms cold and 780 ms per turn before the first text, about 2713 ms before the turn ends, on this machine, before any model time. A supervisor that waits for "turn finished" waits for whatever hooks run after the reply.
4. **Codex's memory is its MCP servers.** Without them a session is about 71.5 MiB in 2 processes; with the owner's 12 configured servers (which each thread starts) it is about 439.3 MiB in 10 processes, 368 MiB more and about 1914 ms slower to the first token, and some of them fail to start (the table). `mcp_servers={}` does not remove servers the configuration already names (a setting is merged into the configuration); each is disabled with `-c mcp_servers.<name>.enabled=false`. (That `mcp_servers={}` changes nothing was seen in an earlier run of this spike's script, which the record does not keep: the same ten processes and the same memory.)
5. **The owner's configured Codex default model is refused for the account.** `~/.codex/config.toml` names `gpt-6-sol`; the server answered every turn with a 400 (`model_not_found`: "not supported when using Codex with a ChatGPT account"). The turn did not hang: it ended as `turn/completed` with status `failed` and the reason, and no text. A backend that waits only for text hangs (the first version of this spike's script did, for its whole timeout). `model/list` gives what the account can use: gpt-6-astra, gpt-5.6-sol, gpt-5.6-terra, gpt-5.6-luna (default `gpt-6-astra`).
6. **Codex stayed up for 30 minutes** and answered all 15 turns, but its idle memory did not hold still: it rose about 10 MiB over the half hour (above), after being as high as 126.6 MiB in the first two minutes. That is thirty minutes of one idle-ish session: whether the rise continues is not known, and it is not stability over days.
7. **A child CLI must not inherit the parent's `CLAUDE*` variables.** The supervisor builds the environment it gives a backend; it does not pass its own through.

## What it did not measure
- **Work.** Every turn was one word. A session that has read files and run tools holds more memory and takes longer; no figure here is for that. ADR 0009's figure of about 2.2 GB for four warm Claude processes was measured under other conditions and is not reproduced or refuted here; four isolated idle sessions would be about four times the Claude figure above, and that is arithmetic, not a measurement.
- **Several sessions at once**, and what a cap on warm sessions should be.
- **Permission prompts answered by the host** (Claude's `--permission-prompts host` and permission requests over the stream; Codex's approval requests, which a policy of `never` and a read-only sandbox never produced): the approval gate (ADR 0007) has to be built and tested against them.
- **How a hook fails.** Whether a hook that is slow, crashes or cannot be reached lets the tool run or stops it was not tested; a gate that fails open would not be a gate. The hook scenarios ran once each.
- **Claude's MCP servers:** the tree of every Claude run was `claude.exe` and `conhost.exe`, so none of the owner's Claude MCP servers was started or measured; the review of this record found an `mcpServers` entry of 11 names in the owner's Claude settings, and why none started here (a lazy connection, or a setting that was not read) was not investigated.
- **Codex's own hooks** (the protocol has `hook/started` and `hook/completed`), the effect of the failed MCP servers on Codex's start-up, and starting Codex through its npm shim.
- **Claude over a long session**, Codex over days, Codex with `approvalPolicy` other than `never`, and ACP (ADR 0009's third backend).

## Consequences
- ADR 0009's decision stands; nothing here argues for a different protocol.
- For the session supervisor and the approval gate: build the backend's environment explicitly; enforce Claude's Deny with a `PreToolUse` hook and test that it fails closed; enforce Codex's with the approval requests the protocol sends; choose each session's MCP servers on purpose and not by inheriting the owner's; do not count a Claude turn as finished before the hooks that run after its reply have finished, or decide on purpose not to wait for them.
- For the Codex backend: pass an explicit model from `model/list`, and treat `turn/completed` with a failed status as an error to show the owner, with its words. The owner's configured model being refused is a fact about this machine that the owner may want to know and fix; it is also the case the backend must show honestly.
- Sizing a warm-session cap waits for a measurement under work.

## Evidence
`docs/measurements/2026-11-19-agent-backends.json` (raw runs), `scripts/measure-agent-backends.mjs`, `src/tools/agentSpike.ts` and its tests, and `src/tools/agentBackends.test.ts`, which recomputes every figure in this record from the raw runs and holds the tables and the numbers in the prose to them.
