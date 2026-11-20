# 0016 — Agent backend spike: what Claude's stream-json mode and Codex's app server measured

Status: proposed (2026-11-19).

## Context
ADR 0009 chose long-lived stdio backends (Claude over `stream-json`, Codex over `app-server`) and committed to a spike before building on them: per-backend latency and memory, whether hooks run in stream-json mode (a third-party guide said they do not run in `--print` mode, and Dream Studio relies on hooks), and whether the Codex server stays stable. Work order 8245b799 is that spike. The plan allowed a week; **this is a bounded measurement, not the week**: a few runs of a few turns each and one 30-minute Codex session. What it did not measure is listed below, and is part of the result.

## Method
`scripts/measure-agent-backends.mjs` starts the real command lines as a session supervisor would and records every run in `docs/measurements/2026-11-19-agent-backends.json` (the raw runs, with the versions and the names of the variables it removed). Claude 2.1.322 (Claude Code) and codex-cli 0.154.0, Node v26.7.0, on the owner's Windows 11 machine, on the owner's accounts.
- **Each turn is one word** ("Reply with exactly the one word: OK") on the cheapest setting each CLI offers (Claude's `haiku` alias; Codex's reasoning effort `low`), so the figures are for the start and the round trip, not for work. A one-word Claude turn cost about half a cent.
- **Throwaway sessions:** Claude with `--no-session-persistence`, Codex with an `ephemeral` thread, each in a new empty folder, so nothing is left in the owner's histories.
- **The child's environment** is the parent's without the 16 variables that begin with `CLAUDE` (this run was started from inside a Claude Code session, which sets them; a child that inherits them behaves as a child of that session). The names are in the record.
- **Times** are milliseconds from the start of the process, or from sending the turn, to the first text and to the end of the turn, on the machine's clock, network included. **Memory** is the private working set summed over the CLI and every process below it, by the tools of work order c419f691; it is read when a session is idle.
- Each cell is the lowest, middle and highest of the runs (the middle of an even count is the mean of the middle two). Three runs of each setting: a spread, not a distribution. The machine's other load was not recorded, and the vendors' latency varies; the runs were made back to back.

## Results

### Claude over stream-json
Times in ms (lowest / middle / highest); "init" is from the start of the process to the first `system` `init` event; "cold" is from the start of the process to the first text; "warm" is the second and third turns of a session, from sending to the first text; memory is after those turns.

| settings | runs | start to init | cold first token | warm first token | memory (MiB) | processes |
|---|---|---|---|---|---|---|
| isolated (no user settings, hooks or MCP servers) | 3 | 336 / 345 / 349 | 965 / 974 / 989 | 531 / 587 / 616 | 162.6 / 163.6 / 164.1 | 2 |
| the owner's own settings (hooks, plugins) | 3 | 1148 / 1201 / 1217 | 1767 / 1836 / 1862 | 1191 / 1246 / 1675 | 178.6 / 179.7 / 182.1 | 2 |

The owner's hooks add about 862 ms to the cold first token and about 660 ms to a warm turn (the difference of the middle values). In every run the process ended by itself when its input was closed, in under a second.

### Hooks in stream-json mode
A settings file gave Claude a hook for each of `SessionStart`, `UserPromptSubmit`, `PreToolUse`, `PostToolUse` and `Stop`, each writing a line when it ran; the turn asked for one `Bash` command. In the second scenario the `PreToolUse` hook answered with `permissionDecision: "deny"`.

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

The last column counts what the server reported as started, which includes Codex's own `codex_apps`; the other 12 are the owner's.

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

## What it shows
1. **Both backends work as ADR 0009 assumed.** Claude's long-lived stream-json process answers a second turn in about half a second and stays at about 163.6 MiB idle in two processes. Codex's protocol was checked against the installed CLI's own generated schema (`codex app-server generate-json-schema`: `initialize`, `thread/start`, `turn/start`, the `turn/*`, `item/*` and `hook/*` notifications, and server requests for approvals such as `item/commandExecution/requestApproval`), not against a mirror of its README, as ADR 0009 asked.
2. **Hooks do run in Claude's stream-json mode.** All five fired, and a `PreToolUse` hook that denies stops the tool from running: the tool never ran and the result came back as an error. That is a working way to enforce a Deny on Claude (ADR 0007), and it contradicts the third-party guide for this version in this mode.
3. **The owner's own hooks are a real part of latency:** about 862 ms cold and 660 ms per turn on this machine, before any model time.
4. **Codex's memory is its MCP servers.** Without them a session is about 71.5 MiB in 2 processes; with the owner's 12 configured servers (which each thread starts) it is about 439.3 MiB in 10 processes, 368 MiB more and about 1914 ms slower to the first token, and some of them fail to start (the table). `mcp_servers={}` does not remove servers the configuration already names (a setting is merged into the configuration); each is disabled with `-c mcp_servers.<name>.enabled=false`. (That `mcp_servers={}` changes nothing was seen in an earlier run of this spike's script, which the record does not keep: the same ten processes and the same memory.)
5. **The owner's configured Codex default model is refused for the account.** `~/.codex/config.toml` names `gpt-6-sol`; the server answered every turn with a 400 (`model_not_found`: "not supported when using Codex with a ChatGPT account"). The turn did not hang: it ended as `turn/completed` with status `failed` and the reason, and no text. A backend that waits only for text hangs (the first version of this spike's script did, for its whole timeout). `model/list` gives what the account can use: gpt-6-astra, gpt-5.6-sol, gpt-5.6-terra, gpt-5.6-luna (default `gpt-6-astra`).
6. **Codex stayed up for 30 minutes** and answered all 15 turns; idle memory moved between 48.9 and 58.8 MiB with no steady climb, and was as high as 126.6 MiB in the first two minutes, after which it fell back. That is thirty minutes of one idle-ish session, not stability over days.
7. **A child CLI must not inherit the parent's `CLAUDE*` variables.** The supervisor builds the environment it gives a backend; it does not pass its own through.

## What it did not measure
- **Work.** Every turn was one word. A session that has read files and run tools holds more memory and takes longer; no figure here is for that. ADR 0009's figure of about 2.2 GB for four warm Claude processes was measured under other conditions and is not reproduced or refuted here; four isolated idle sessions would be about four times the Claude figure above, and that is arithmetic, not a measurement.
- **Several sessions at once**, and what a cap on warm sessions should be.
- **Permission prompts answered by the host** (Claude's `--permission-prompts host` and permission requests over the stream; Codex's approval requests, which a policy of `never` and a read-only sandbox never produced): the approval gate (ADR 0007) has to be built and tested against them.
- **How a hook fails.** Whether a hook that is slow, crashes or cannot be reached lets the tool run or stops it was not tested; a gate that fails open would not be a gate.
- **Claude over a long session**, Codex over days, Codex with `approvalPolicy` other than `never`, and ACP (ADR 0009's third backend).

## Consequences
- ADR 0009's decision stands; nothing here argues for a different protocol.
- For the session supervisor and the approval gate: build the backend's environment explicitly; enforce Claude's Deny with a `PreToolUse` hook and test that it fails closed; enforce Codex's with the approval requests the protocol sends; choose each session's MCP servers on purpose and not by inheriting the owner's.
- For the Codex backend: pass an explicit model from `model/list`, and treat `turn/completed` with a failed status as an error to show the owner, with its words. The owner's configured model being refused is a fact about this machine that the owner may want to know and fix; it is also the case the backend must show honestly.
- Sizing a warm-session cap waits for a measurement under work.

## Evidence
`docs/measurements/2026-11-19-agent-backends.json` (raw runs), `scripts/measure-agent-backends.mjs`, `src/tools/agentSpike.ts` and its tests, and `src/tools/agentBackends.test.ts`, which recomputes every figure in this record from the raw runs and holds the tables above to them.
