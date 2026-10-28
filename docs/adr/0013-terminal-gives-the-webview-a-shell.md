# 0013 — The terminal gives the webview a shell; the webview's own content is the boundary

Status: proposed (2026-10-28)

## Context
The terminal (ADR 0006) is five Tauri commands the webview calls: `pty_spawn`, `pty_write`, `pty_resize`, `pty_ack`, `pty_kill`. A shell is code execution as the user, so any script running in the webview can do anything the user can on this machine: open up to 16 shells, in the home directory or any directory it names, and type into them. The review of the terminal work order (914b75d6) found that the code and its comments did not say this and read as if the commands were a narrow, safe surface.

Two facts about the mechanism, from the Tauri 2.12.4 source (`src/webview/mod.rs`, the access check before a command runs):
- The app's own commands are not governed by the capability file (`capabilities/default.json`, `permissions: []`). Tauri checks them against capabilities only when the app declares an app manifest (it does not), or when the request comes from a non-local origin.
- A request from a non-local (remote) origin is rejected for the app's own commands unless a capability lists that origin under `remote`. None does.

So the empty capability list limits nothing for the app's own pages, and a foreign page is kept out by Tauri's default, not by anything we wrote.

## Decision
- **Accept that the terminal is a shell.** The commands let the webview start only the user's default shell, in a directory and at a size, and send it input. They take no program, command line, arguments or environment from the webview, so there is no second way to run something beside the shell itself. We do not try to restrict what is typed into the shell: that restriction would be a fake boundary.
- **The boundary is the webview's own content.** Nothing remote and no untrusted HTML may be rendered in the webview, and agent or tool output is shown as text, never as markup, unless it is sanitized first. A script injected into the app's page can run commands as the user, so a cross-site-scripting hole is a remote-code-execution hole. The production content-security policy keeps `script-src 'self'`; the development policy is looser (inline scripts and the local dev server) and is for development only.
- **A terminal belongs to the page that opened it.** Each session records the label of the webview that spawned it. When that webview starts a new page (a reload) or its window closes, its terminals are ended, because the page has lost the channel and the session ids and nothing could reach them again. Sessions are capped at 16.
- **Keep `permissions: []`, add no shell or process plugin, and keep the commands narrow.** `src/config.test.ts` holds these: no program, argument or environment parameter on any terminal command, the exact parameters of `pty_spawn`, no shell or process plugin, empty capability permissions, and the page-load and window-close wiring.

## Alternatives rejected
- **An allowlist of programs or commands.** The point of a terminal is to run arbitrary commands. A list would block real use and give a false sense of safety.
- **The Tauri shell plugin with a scope.** Its scope names programs, which is the same fake boundary, and it adds a plugin and its permissions to the surface.
- **Asking the user to confirm each spawn in the webview.** The confirmation would be drawn by the same webview a compromised script controls, so it would protect nothing.
- **No terminal.** The owner wants one in the app; agent sessions (ADR 0005, 0006) also need the PTY.

## Consequences
The security of the terminal is the security of the webview. Every feature that renders content (markdown, diffs, agent messages, file previews) must be reviewed against this ADR. The checks that need a running webview with a foreign origin, a second webview, or a hostile page are not tested here.

Not decided here, and possible later hardening:
- Declare an app manifest so each terminal command needs an explicit permission, scoped to the main window. This would make the capability file mean something for these commands.
- Check which page owns a session id in `pty_write`, `pty_resize`, `pty_ack` and `pty_kill`. Only `pty_spawn` records the owner today, which is enough for one window and not for several.
- Close the narrow race where a spawn already in flight when the page reloads creates a session after the page's sessions were ended; it is ended at the next reload or window close.
- Approval of what an agent runs in a terminal is a separate gate (ADR 0007), not this one.

## Evidence
The access rule is read from the Tauri 2.12.4 source, not from its documentation, and not exercised with a foreign origin. What was run: the terminal tests against a real pseudo-terminal on Windows and Linux, the review lanes of work order 914b75d6 (rounds 2 to 4), and a run in the real Tauri window that confirmed output, input, exit, the cap and the end of terminals on reload. No test attacks the webview with injected script.
