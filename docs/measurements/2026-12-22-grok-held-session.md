# Grok held session, 2026-12-22

Grok 1.0.116 at `C:\Users\danni\.grok\bin\grok.exe`, signed in, Windows 11. The probes spoke ACP on stdio with `--permission-mode default` and `--no-subagents` before `agent --no-leader stdio`. No `--sandbox`. The probe rejected a write permission. It did not run Dream Command's gate, so a write that the CLI asks about is not a gate decision.

## Shell Ask and shell Deny

Both a command Deny (Research's flags: `--deny Bash(*)` and disallowed `bash`, `shell`, `run_terminal_command`) and a command Ask (Builder's flags: the same, plus `--disable-web-search`) called `run_terminal_command` for `echo`. The tool update was a permission denial. There was no `session/request_permission`. The assistant said the command did not run and named a deny rule on bash.

- Research session `01a29f93-0fac-75f0-92cc-a76598572b9b`.
- Builder session `01a29f93-9a46-77b0-aa4a-6edd63d4a90a`.

`echo` is still the only shell command in this note. Windows `dir` was not run.

## Writes still ask

With those same flags, a request to create a file sent `session/request_permission`. The probe chose `reject-once`. No file was left in the working directory.

- Research session `01a29f90-ecf3-78f2-9516-f6c732e82e36`, tool title `Write` of `grok-research-wrote.txt`.
- Builder session `01a29f91-8fef-7951-991b-5edcc31714c7`, tool title `Write` of `grok-builder-wrote.txt`.

The Research profile denies edits in the gate. This probe did not attach the gate, so the CLI still asked.

## Web search without `--disable-web-search`

Research flags do not pass `--disable-web-search`. Session `01a29f94-de6f-7aa0-a503-ea5940ac4da2` was asked to search for `grok-research-marker`. The first tool call was not named `search` in the fields this probe read. The assistant then said a web search returned 10 results. There was no `session/request_permission`. The tool's own name was not extracted, so this is the assistant's report, not a captured tool name.
