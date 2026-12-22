# Grok ACP permissions, 2026-12-22

Grok 1.0.116 at `C:\Users\danni\.grok\bin\grok.exe` (not on `PATH`), Windows 11. Two probes. The first one's assistant text was not collected (the script read the prompt result and missed `session/update` chunks), so it is used only where a file or a permission request was recorded. The second probe collected the assistant text. Neither probe passed `--sandbox`.

## Sign-in and the allow-listed environment

`grok models` with the allow-listed environment exited 0. Stdout:

```
You are logged in with grok.com.

Default model: grok-4.7

Available models:
  * grok-4.7 (default)
  - grok-4.7-build-fast
  - grok-4.6
  - grok-4.5
```

Present in that child: `PATH`, `PATHEXT`, `SYSTEMROOT`, `SYSTEMDRIVE`, `WINDIR`, `COMSPEC`, `USERPROFILE`, `HOMEDRIVE`, `HOMEPATH`, `APPDATA`, `LOCALAPPDATA`, `TEMP`, `TMP`, `PROGRAMDATA`, `PROGRAMFILES`, `PROGRAMFILES(X86)`, `PROGRAMW6432`, `COMMONPROGRAMFILES`, `USERNAME`, `USERDOMAIN`, `COMPUTERNAME`, `NUMBER_OF_PROCESSORS`, `PROCESSOR_ARCHITECTURE`, `OS`. `HOME`, `TMPDIR`, `LANG`, `LC_ALL`, `TZ`, `SHELL`, the proxy variables, and the SSL certificate variables were unset on this machine, so they were not in the child. Login still succeeded.

## A write asks, and allow-once writes the file

Command shape: `--permission-mode default` before `agent --no-leader stdio`. Session `01a29f41-5c47-7f20-8d44-33a1aa7aecde`. `session/new` returned with no error. The write sent `session/request_permission` (id `0`). Tool name `_meta["x.ai/tool"].name` was `write`, the top-level name was empty, and the ACP kind was `edit`. Options: `allow-edits-session` / `allow_always`, `allow-once` / `allow_once`, `reject-once` / `reject_once`. Answering `allow-once` left a file whose contents were exactly `allow-once-written`. The turn ended with `stopReason: "end_turn"`. The process exited 0 and stderr was empty. `--permission-mode default` did not auto-approve the write.

The same run's read, echo, and web turns also ended with `end_turn` and no permission request. Their assistant text was not collected, so they are not used as evidence that the tools ran. The next probe is.

## Reads, echo, and web search do not ask

Session `01a29f44-7200-7e92-9aa5-2c7f7eca99d8`. Working directory `C:\Users\danni\AppData\Local\Temp\grok-acp-work2-hLEG3W`. `session/new` error was null. Every phase exited 0 with empty stderr.

- **Read.** Assistant text: "I'll read `note.txt` and reply with its exact contents.marker-read". Tools seen: `read_file` (twice) and `tool_call_update`. No `session/request_permission`. The file's marker was in the answer. Stop: `end_turn`.
- **Shell.** The command was `echo grok-shell-marker`. Assistant text: "I'll run that command now.grok-shell-marker". Tools seen: `run_terminal_command` (not `bash`) and `tool_call_update`. No `session/request_permission`. Stop: `end_turn`. The marker was in the answer, so the command's output reached the model.
- **Web.** Assistant text: "I'll search for that query and report whether anything came back.Yes. The search returned results." Tools seen: `search` (not `web_search`) and `tool_call_update`. No `session/request_permission`. Stop: `end_turn`.

## session/load restores the conversation

`session/load` of `01a29f44-7200-7e92-9aa5-2c7f7eca99d8` returned a result and no error (`loadOk` true, `loadError` null). The following prompt asked for an exact token `RULES-B` and sent a new `_meta.rules`. The assistant text was:

"Measurement rules A: use only the tool the user names. Yes, an earlier turn mentioned marker-read."

Stop: `end_turn`. No permission request. The model quoted the earlier rules and remembered `marker-read`. It did not answer `RULES-B`. That shows the conversation was restored. It does not by itself prove the CLI discarded the rules sent on the load.

The first probe's `session/load` of `01a29f41-5c47-7f20-8d44-33a1aa7aecde` also returned with `loadOk` true and `loadError` null. Its assistant text was not collected.

## Deny flags stop the silent tools inside the CLI

A new session was started with `--permission-mode default`, `--deny Read(**)`, `--deny Bash(echo)`, `--disable-web-search`, and the disallowed-tool names, before `agent --no-leader stdio`. `session/new` error was null. Stop: `end_turn`. No `session/request_permission`. The assistant said both named calls were denied before they ran, and that there was no `web_search` tool so that search was not called. It quoted:

- `Tool read_file was not executed: Denied by permission policy: deny rule on read matching "**"`
- `Tool run_terminal_command was not executed: Denied by permission policy: deny rule on bash matching "echo"`

The tools list still contains `read_file` and `run_terminal_command`: they were called, then denied. The file marker was not in the answer. A script flag that looked for the string `grok-shell-marker` was true because the assistant quoted the command `echo grok-shell-marker` while saying it was not executed. The echo did not succeed.

`Bash(*)` was not passed on its own. Windows `dir` was not run. An Ask on shell commands is therefore only the echo patterns that were measured, not every shell command.
