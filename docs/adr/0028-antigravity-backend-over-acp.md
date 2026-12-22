# 0028 — The Antigravity backend: one long-lived `agy acp` process per session, over ACP JSON-RPC on stdio

Status: proposed (2026-12-22).

## Context
ADR 0009 chose three backends behind one `SessionBackend` interface: Claude (`stream-json`), Codex (`app-server`), and an ACP (Agent Client Protocol) backend added later. Google Antigravity's CLI (`agy`) ships a native ACP JSON-RPC 2.0 stdio server (`agy acp`), avoiding both a Python SDK sidecar (ADR 0002's memory budget) and the Antigravity desktop app's local `ConversationService` HTTP API (which only runs when the IDE/app is open and bypasses Dream Command's approval gate, process tree, and hand-off MCP server).

## What the real CLI was seen to do
Measured on 2026-12-22 with **`agy` 1.6.2** on Windows 11, authenticated as **Gemini Teams Standard** (`ws-gemini-teams-standard-tier`), running `C:\Users\danni\AppData\Local\agy\bin\agy.exe acp --process-per-session` (installed via `install.ps1`; not added to the active PATH automatically):

1. **Handshake (`initialize`, `protocolVersion: 1`)** returned `agentInfo: {"name": "Antigravity ACP Server", "version": "1.6.2"}`, `loadSession: true`, `sessionCapabilities: {resume, close, load, list, additionalDirectories, fork}`, `mcpCapabilities: {http: true}`, `authMethods: ["oauth-personal", "gemini-api-key", "agent-platform"]`, and `_meta.antigravity: {tier: true, systemPrompt: {append: true}, autoReview: true, turnUsage: true}`.
2. **Environment isolation and auth:** with a minimal Windows allow-list environment (zero `ANTIGRAVITY_*`, `CLAUDE*`, or `GEMINI_*` variables), `agy acp` authenticated cleanly using its own stored login.
3. **Session creation (`session/new`)** returned a UUID `sessionId`, 17 models (`gemini-4-neon-{low,medium,high,xhigh}`, `gemini-4-carbon-{low,medium,high}`, `gemini-helium-{low,medium,high,xhigh}`, `gemini-4-hydrogen-{low,medium,high,xhigh}`, `gemini-pro-orchestrator-neon`, `gemini-pro-orchestrator`; default `gemini-4-neon-high`), modes (`default`, `accept-edits`, `auto`, `plan`), and `configOptions`. Passing `_meta: {"antigravity": {"systemPrompt": {"append": "..."}}}` appended agent instructions verbatim.
4. **Model selection (`session/set_model`)** accepted `{"sessionId", "modelId"}` and returned `{}`.
5. **Streaming and turn end (`session/prompt`)** emitted `session/update` notifications (`agent_message_chunk`, `tool_call`, `tool_call_update`, `usage_update`, `available_commands_update`, `config_option_update`, `session_info_update`) and resolved with `stopReason` (`"end_turn"` or `"cancelled"`) and `usage`.
6. **Tool permissions (`session/request_permission`):**
   - **Workspace reads (`read_file` inside workspace) and web search (`search_web`, `kind: "search"`) ran without asking the host** (0 permission requests observed).
   - **Out-of-workspace reads (`read_file` outside workspace)**, writes (`write_file`), in-place edits (`edit_file`, `kind: "edit"`), shell commands (`run_command`, also used by the model for directory listing, file search, file deletion via `Remove-Item`, and URL fetching via `Invoke-WebRequest`), and MCP tool calls (`call_mcp_tool`) each sent `session/request_permission` with a string JSON-RPC `id` (e.g. `"jetski-acp-front:2"`) and options `[{"optionId": "allow", "kind": "allow_once"}, {"optionId": "deny", "kind": "reject_once"}]`.
   - Answering `allow_once` executed `write_file`, `edit_file`, and `run_command`; answering `reject_once` blocked out-of-workspace `read_file`, `write_file`, and `run_command` (including deletion and URL fetch) without performing the action.
   - **MCP tool call shape:** `agy acp` reported `toolCall.name = "call_mcp_tool"` with `args: {"Arguments": ..., "ServerName": "<server>", "ToolName": "<tool>"}` rather than `mcp__<server>__<tool>`.
7. **Interrupt (`session/cancel`)** sent while a `session/request_permission` waited caused `agy` to mark the tool call failed and resolve `session/prompt` with `stopReason: "cancelled"` before a late permission response arrived; a follow-up `session/prompt` succeeded on the same process.
8. **Resume (`session/load`):** a valid `sessionId` across a new `agy acp` process replayed 19 `session/update` notifications (`tool_call`, `agent_message_chunk`, `user_message_chunk`), retained conversation memory, and **refreshed `_meta.antigravity.systemPrompt.append`** (a session created with `[INST-V1]` and resumed with `[INST-V2]` replied `[INST-V2]`). An unknown ID returned JSON-RPC error `-32002` (`"Session not found: ..."`).
9. **HTTP MCP servers (`mcpServers` in `session/new`)** accepted ACP's array shape `[{"name", "type": "http", "url", "headers": [{"name", "value"}]}]`, sent `server/discover`, `initialize` (`protocolVersion: "2025-11-25"`), `notifications/initialized`, `tools/list`, `notifications/roots/list_changed`, and `tools/call` with the `Authorization: Bearer` header, and gated `tools/call` behind `session/request_permission`. Verified end-to-end against Dream Command's own `HandoffServer` (`antigravity_real::a_real_antigravity_agent_calls_the_handoff_server_through_the_approval_gate`).
10. **Sandbox (`--sandbox --process-per-session`)** worked on Windows 11: `echo sandbox-ok` asked permission, ran after Allow, and exited with code 0.
11. **Warm process-tree memory** (measured on Windows 11 after 3 tool-using turns, 3 samples 1 s apart): 2 `agy.exe` processes (front + per-session worker), **195.6–196.3 MiB private working set** (`WorkingSetPrivate`), 348.3–349.0 MiB working set, 271.2–272.4 MiB private bytes — well under ADR 0002's 600 MB budget.

## Decisions
1. **One `agy acp --process-per-session` process per session** (`BACKEND_NAME = "antigravity"`), adopted into `ProcessTree` (Windows Job Object / Unix process group), with `creation_flags(0x0800_0000)` on Windows and dedicated stdin, stdout, stderr (masked tail), and event-pump threads.
2. **Sandbox enabled by default (`Sandbox::Enabled`):** passes `--sandbox`; never passes `--dangerously-skip-permissions`. `Sandbox::Disabled` is refused before spawn when paired with `Approvals::Refuse`.
3. **Allow-listed environment (`launch::environment`):** modeled on Codex's `KEPT` list so parent `ANTIGRAVITY_*`, `CLAUDE*`, and `GEMINI_*` variables never leak into child sessions.
4. **Program discovery (`launch::default_program`):** checks `PATH` (`agy.exe` / `agy.cmd` on Windows, `agy` on Unix), then falls back to `%LOCALAPPDATA%\agy\bin\agy.exe` (Windows) or `$HOME/.local/bin/agy` (Unix). Re-resolved at each `start()` when configured with the default `"agy"` name, and `NotFound` errors include platform-specific install and `agy acp --login` instructions.
5. **Session persistence (`acp-sessions.json`):** atomic temp-file + rename mapping Dream Command `session_id` to `agy` UUID `sessionId`. A resume with `had_messages` refuses if no record exists or `session/load` fails, never silently starting an empty session. Replayed `session/update` notifications during `session/load` are discarded so resumed history is not re-logged.
6. **Agent instructions:** passed via `_meta.antigravity.systemPrompt.append` on `session/new` and `session/load`. An agent session fails to start if `InstructionsOf` is missing or errors.
7. **HTTP MCP (`ToolAccess` translation):** converts Dream Command's `ToolAccess.mcp_config` into ACP's `mcpServers` array over stdio JSON (never on argv), expanding `${VAR}` strictly from `access.env`, and revoking the token via `access.release` on failure and `stop()`. **Fail closed on strict MCP mode (ADR 0023):** when `ToolAccess.strict_mcp` is `true`, `AntigravityFactory::start` revokes the minted token and refuses to start because `agy acp` does not yet offer a per-session flag that disables user-configured MCP servers.
8. **Canonical approval-gate mapping (`protocol::normalize_tool`):**
   - `call_mcp_tool` with non-empty `ServerName` and `ToolName` becomes `mcp__<ServerName>__<ToolName>`, preserving `Capability::Handoffs`, `Capability::Connections`, and `connection_of()`.
   - Built-in tools map to `Read` (`read_file`, `view_file`, `list_dir`, `find_by_name`, `grep_search`), `Write` (`write_file`), `Edit` (`edit_file`, `replace_file_content`, `multi_replace_file_content`, `delete_file`), `Bash` (`run_command`, `send_command_input`, `command_status`), and `WebFetch` (`search_web`, `read_url_content`).
   - Non-empty unknown names are preserved verbatim so unknown-tool policy applies.
   - `Approvals::AskHost` queues concurrent requests one at a time with supervisor request id `agy-<rpc_id>`, attaches a sanitized `detail` preview via `summarize_tool_input`, and answers only with `allow_once` or `reject_once` (never `allow_always`); `Approvals::Refuse` immediately answers `reject_once`.
9. **Registered in `AppSupervisor`** alongside Claude (and Codex when signed in) via `open_with_backends` and exposed in `AgentsPanel/choices.ts`.

## What the gate can and cannot enforce
- **Can:** edits/writes (`Write`/`Edit`), out-of-workspace reads (`Read`), shell commands (`Bash`), and MCP tool calls (`mcp__<server>__<tool>`) reach the gate when `agy acp` sends `session/request_permission`. Denied tools are answered with `reject_once` and logged in the hash-chained audit log.
- **Cannot (`gate_limits()`):**
  - Reading files inside the workspace (such as `read_file`) runs without sending `session/request_permission`, so the gate never sees it and a rule or profile denying `Read` does not stop it.
  - Web search (`search_web`) runs without sending `session/request_permission`, so the gate never sees it and a rule or profile denying `Network` does not stop it.
  - When `Sandbox::Disabled` is chosen, `gate_limits()` also warns that allowed commands run outside `--sandbox`.

## Not yet checked
- Running the `AgentsPanel` UI inside a live `npm run tauri:dev` window (unit and backend integration tests pass).
- Non-Windows hosts and `agy` versions other than 1.6.2.
