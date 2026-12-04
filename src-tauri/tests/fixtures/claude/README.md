# What the real `claude` printed

Lines of `claude -p --input-format stream-json --output-format stream-json --verbose --include-partial-messages`, version
2.1.330 (Claude Code), recorded 2026-11-23 on Windows 11 by `scripts/record-claude-stream.mjs` (work order 5180c9e9,
ADR 0018). One JSON object per line, in the order the CLI printed them. `tests/claude_stream.rs` reads every line.

| file | what was done |
|---|---|
| `plain-turn.jsonl` | one turn: "Reply with exactly the one word: OK" |
| `interrupt.jsonl` | a long turn interrupted with a `control_request` (`interrupt`), then a second turn on the same process |
| `tool-denied.jsonl` | a `Bash` tool call with `--permission-prompt-tool stdio`; the host answers deny |
| `tool-allowed.jsonl` | the same, answered allow |
| `tool-no-prompt-tool.jsonl` | the same with `--permission-prompts none`: nothing is asked and the tool does not run |
| `resume-missing.jsonl` | `--resume` of a session id that has no history: one failed `result`, exit code 1 |
| `tool-interrupt.jsonl` | a permission request waiting, and the host interrupting instead of answering: the CLI withdraws the request (`control_cancel_request`), answers the interrupt and ends the turn aborted (`aborted_tools`); the process then takes the next turn |
| `tool-parallel.jsonl` | two tool calls asked for in one step: the CLI asked about them one at a time (the second request came after the first was answered) |
| `tool-host-no-prompt-tool.jsonl` | the same tool with `--permission-prompts host` and no prompt tool: nothing is asked and the tool does not run |
| `model-error.jsonl` | `--model` of a model that does not exist: a failed `result` (`api_error`) with the CLI's words, and then the process ends with exit code 1 |
| `queued-turns.jsonl` | a message sent while a turn was running: the CLI finished the first turn, then ran the second as a turn of its own (two `init`, two `result`) |

## What was removed

The machine's and the account's details, and nothing else: the `system` `init` line (which lists the tools, plugins, MCP
servers and paths of the machine) is cut to its type, session id, model, permission mode and version; `rate_limit_event`
lines (account limits) are cut to their type; the temporary working folder is written `<cwd>`; and the machine's user name,
where it was left in a path fragment, is written `xxxxx` (the first version wrote `user`, in the places a line-by-line replacement reached); a name that the model streamed in pieces (`dan` in one text event and `ni` in the next, which a replacement made line by line misses, and which one fixture had) is found in the whole stream of a recording and replaced where it lies, with `x`, so that the pieces keep their lengths. Every cut line says so in a `_redacted` field. Nothing else was
edited, so the key order and the values are the CLI's.

## When the CLI changes

Record again with the script, compare, and say in ADR 0018 what differs. A line kind this version does not print is `Other`
to the reader, never an error: a new kind of line must not end a session.
