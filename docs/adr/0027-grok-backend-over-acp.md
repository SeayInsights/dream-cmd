# 0027 — The Grok backend: one long-lived `grok agent stdio` process per session, over ACP JSON-RPC on stdio

Status: proposed (2026-12-22).

## Context
ADR 0009 chose backends behind one `SessionBackend`. Claude speaks stream-json. Codex speaks app-server and is registered when that CLI is signed in. Grok Build's CLI speaks ACP on `grok agent stdio`. A one-shot `grok -p` exits after a single prompt, so it cannot take a later turn, an interrupt, or an approval answer.

## What the real CLI was seen to do
Measured on 2026-12-22 with **Grok 1.0.116** (`C:\Users\danni\.grok\bin\grok.exe`, not on `PATH`), signed in to grok.com, on Windows 11. The process was `grok agent --no-leader stdio`.

1. **Handshake (`initialize`, `protocolVersion: 1`)** returned `protocolVersion: 1`, `loadSession: true`, `mcpCapabilities: {http: true, sse: true}`, and `authMethods: ["cached_token", "grok.com"]`.
2. **`session/new`** returned a `sessionId`, `models.currentModelId` `grok-4.7`, and `configOptions` for `model` and `reasoning_effort`. Before that result the process prints notifications, including an `available_commands_update` of about 58 KB. Instructions were sent as `_meta.rules`.
3. **Model (`session/set_config_option`)** with `configId: "model"` and the string `grok-4.5` returned `currentValue: "grok-4.5"`.
4. **A prompt** (`session/prompt`) streamed `agent_message_chunk` and resolved with `stopReason: "end_turn"`.
5. **A file write** sent `session/request_permission` with a numeric `id`. The tool's own name is `_meta["x.ai/tool"].name` (`write`); the ACP `kind` was `edit`. Options were `allow_always` (`allow-edits-session`), `allow_once` (`allow-once`), and `reject_once` (`reject-once`). The prompt did not finish until that request was answered.
6. **Sandbox.** `grok --sandbox workspace agent stdio` printed `warning: sandbox could not be applied: this build has no sandbox enforcement for this platform.` The profile was not in effect.
7. **`--no-subagents`** is accepted before `agent`. It is passed so a child agent inside the CLI cannot act on a path this host does not see. Dream Command's own hand-offs remain the way one agent reaches another.

A second measurement the same day, with `--permission-mode default` in front of `agent --no-leader stdio`, is written in `docs/measurements/2026-12-22-grok-acp-permissions.md`. It is the source for what follows about reads, echo, web search, `session/load`, and deny flags. The spike above did not answer its permission request. A run between that spike and the permissions note answered `allow-once` and recorded the file, but did not collect the assistant's words, so it is not used as evidence of what the model said.

## Decisions
1. **One process per session** (`BACKEND_NAME = "grok"`). The process has its own stdin, stdout, a masked stderr tail, and an event pump, and it is killed when the session ends. The arguments are `--permission-mode default`, `--no-subagents`, then any hold flags, then `agent --no-leader stdio`. `--permission-mode default` was accepted on 1.0.116 and a write still asked. Never `--always-approve`, `--yolo`, or `_meta.yoloMode`.
2. **No `--sandbox` flag.** On this build it does not confine the process, and passing it would claim a wall that is not there.
3. **Allow-listed environment.** The child keeps `PATH`, `PATHEXT`, `SYSTEMROOT`, `SYSTEMDRIVE`, `WINDIR`, `COMSPEC`, `USERPROFILE`, `HOME`, `HOMEDRIVE`, `HOMEPATH`, `APPDATA`, `LOCALAPPDATA`, `TEMP`, `TMP`, `TMPDIR`, `PROGRAMDATA`, `PROGRAMFILES`, `PROGRAMFILES(X86)`, `PROGRAMW6432`, `COMMONPROGRAMFILES`, `USERNAME`, `USERDOMAIN`, `COMPUTERNAME`, `NUMBER_OF_PROCESSORS`, `PROCESSOR_ARCHITECTURE`, `OS`, `LANG`, `LC_ALL`, `TZ`, `SHELL`, `HTTP_PROXY`, `HTTPS_PROXY`, `NO_PROXY`, `SSL_CERT_FILE`, and `SSL_CERT_DIR`. `GROK_*`, `XAI_*`, `CLAUDE*`, and `GEMINI_*` do not enter the child. The CLI reads its own login under the user profile.
4. **Program discovery:** `PATH`, then `%USERPROFILE%\.grok\bin\grok.exe` (Windows) or `$HOME/.grok/bin/grok` (Unix).
5. **Session persistence (`grok-sessions.json`)** maps a Dream Command session id to Grok's `sessionId`. A resume with history refuses when that record is missing or `session/load` fails. Replayed `session/update` lines during `session/load` are discarded.
6. **Instructions** go in `_meta.rules` on `session/new` and `session/load`. An agent session does not start when those instructions cannot be read.
7. **Model** is `session/set_config_option` with `configId: "model"`. `agent_models` is an eighth command beside the seven in ADR 0021. It asks `grok models` and the panel offers what it prints. When that probe cannot be run, the panel offers `grok-4.7`, `grok-4.7-build-fast`, `grok-4.6`, and `grok-4.5`. A typed name is still accepted.
8. **Approvals.** `allow_once` / `reject_once` only. `allow_always` is never selected. Request ids are `grok-<rpc id>`. Concurrent requests are announced one at a time.
9. **Tool names.** The pointer is `/_meta/x.ai~1tool/name` because JSON Pointer writes `/` as `~1`. Measured on 1.0.116: `write` → `Write`, `read_file` → `Read`, `run_terminal_command` → `Bash`, and `search` (the web search that ran) → `WebSearch`. A later tool that used the name `search` for a file search would be treated as network. An MCP call with a server and a tool becomes `mcp__<server>__<tool>`.
10. **Strict MCP is refused.** `session/new` has an `mcp_merge` phase, so this host cannot yet promise that the servers it passed are the only ones loaded.
11. **Registered** in `AppSupervisor` next to Claude, and offered in the Agents panel. Codex is registered only when its CLI is signed in. A missing Grok login does not unregister Grok.
12. **Sign-in is checked when a session starts.** `grok models`, under the same allow-listed environment, must exit 0, and its stdout must contain `logged in` and must not contain `not logged`. Otherwise the start is refused with the sentence "Grok is not signed in. Sign in with `grok login`, then start the session again." The probe's stderr is not shown. A success is remembered for that factory. A failure is tried again on the next start. On 2026-12-22 that command exited 0 and printed `You are logged in with grok.com.` with the allow-listed environment; the variables that were unset on that machine were not in the child.
13. **Hold flags are fixed when the process starts.** A gate preview of `Read`, `WebSearch`, and `Bash` (it does not write the audit log) becomes CLI flags. The preview uses the profile bound for that session (ADR 0026), or the profile in the rules file when the agent names none. A Deny always becomes flags. An Ask on a read or a web search becomes flags, because those were seen to finish without `session/request_permission`. An Ask on a shell command becomes the same flags as a Deny (`--deny Bash(*)` and the shell tool names `bash`, `shell`, and `run_terminal_command`), because Grok 1.0.116 does not ask about a shell command and denying only `echo` would leave every other command open. An Allow adds none. A later change to the rules does not take a flag back. The live gate still answers a tool that asks.
14. **The Agents panel shows whether Grok is signed in before Start.** `agent_signed_in` is a ninth command beside the seven in ADR 0021 and `agent_models`. It runs the same `grok models` check as decision 12 and returns `Some(true)`, `Some(false)`, or `None` for any other backend. It stores no token and does not read the CLI's login file. Grok stays registered either way. The start refusal sentence in decision 12 is unchanged.

## What the gate can and cannot enforce
- **Can:** a tool use that sends `session/request_permission`. A write did, on 1.0.116. Answering `allow_once` created a file whose contents were `allow-once-written`.
- **Can, by flags chosen before the process starts:** a read or a web search the profile would deny or ask, and any shell command the profile would deny or ask. The 2026-12-22 measurement used `--deny Read(**)` and `--deny Bash(echo)`: the CLI said `read_file` and `run_terminal_command` were not executed (`Denied by permission policy`), sent no `session/request_permission`, and did not return the file. With `--disable-web-search` the model said there was no `web_search` tool and did not call `search`. An Ask on commands passes `--deny Bash(*)` because the CLI does not ask. A later probe the same day saw `echo` denied under that flag with no `session/request_permission` (`docs/measurements/2026-12-22-grok-held-session.md`). A shell command other than `echo` was not run.
- **Cannot:** an OS sandbox on this Windows build. Dream Command does not pass `--sandbox`. A command the gate allows still runs with the owner's own rights. The process tree is killed when the session ends. That is not a sandbox.

## Not yet checked
- A real end-to-end run through the Agents panel.
- Non-Windows hosts and Grok versions other than 1.0.116.
- A shell command other than `echo`. Windows `dir` was not run. A later probe the same day, `docs/measurements/2026-12-22-grok-held-session.md`, passed `--deny Bash(*)` and `echo` was denied by policy with no `session/request_permission`. That was `echo` only.
- Whether `_meta.rules` sent on `session/load` replaces the rules from `session/new`. The loaded session remembered `marker-read` and answered with the earlier rules. It did not answer `RULES-B`.
- An MCP `tools/call`.
