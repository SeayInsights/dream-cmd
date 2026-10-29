# 0014 — File access for the tree and the editor: the webview reads and writes files in a folder it names

Status: proposed (2026-10-29)

## Context
The file tree and the editor (work order 5d98e365) need to list a folder, read a text file and save it. That is three more Tauri commands the webview calls: `fs_list`, `fs_read` and `fs_write`. Like the terminal's (ADR 0013), they are the app's own commands, so no capability file governs them (`permissions: []`), and a foreign origin is kept out by Tauri's default for non-local origins and the content-security policy.

Through them a script running in the webview can read and overwrite any text file the user can, in any folder it names. A shell (ADR 0013) already gives it that and more, so these commands add no reach beyond the terminal. What they add is a second, narrower route to the same files, and a place where a careless editor could damage a file by accident, which is what most of the care below is for.

## Decision
- **Accept it, under the same boundary as ADR 0013: the webview's own content.** The folder is a path the webview supplies, so it is a convenience that keeps a path relative and a mistake contained, not a sandbox. We do not present it as one. Nothing remote and no untrusted HTML may be rendered in the webview; file contents are shown in the editor as text, never as markup, and any later preview of a file (Markdown, images) must be sanitized first.
- **A path stays inside the folder, checked twice.** `fs_list(root, dir, all)`, `fs_read(root, path)` and `fs_write(root, path, text, bom, expected_version)` take a path relative to `root`. It is refused unless it is non-empty, has no NUL, is not absolute, has no drive letter and no `..`; on Windows also no `:` (an alternate data stream), no reserved device name (`NUL`, `CON`, `COM1`) and `\` counts as a separator. The path is then resolved on disk, links and junctions included, and refused if it ends up outside the folder. A file that is itself a link is listed as a link and cannot be saved over.
- **Only text is read, exactly.** A file that is not valid UTF-8, or has a NUL byte, is refused rather than shown with its bytes changed, because saving would write the change back. A UTF-8 byte order mark is taken off and reported so a save can restore it, and the editor keeps a file's CRLF line endings and writes them back on every line. A file with mixed line endings is opened read-only. Files over 10 MiB are refused.
- **A save cannot overwrite what it has not seen.** A file is read with a version (its size and modified time); a save must name it and is refused with a `conflict` error if the file is different on disk. The editor then offers to reload from disk or to overwrite, and never overwrites unasked. A save writes a new file beside the old one and renames it over, so a failure leaves the old file whole. It refuses a read-only file and a file that is gone, and does not create files.
- **A listing is bounded and says what it left out.** One directory per call; `.git`, `node_modules` and `target` folders are left out unless asked for; at most 5000 entries are returned, with the total; a directory of more than 100,000 entries is cut and says so; a name that is not text is counted, not dropped silently.
- **The editor holds one live editor.** Only the tab in front has an editor state; every other tab is its text and its cursor. This is the memory rule behind the editor choice (ADR 0003) and costs the undo history of a tab that is switched away from.
- **Failures arrive with a kind.** The commands return `{kind, message}` so the webview matches on the kind (`conflict`, `pathRefused`, `notText`...) and not on the text.
- **Keep `permissions: []`, add no plugin, and start no program.** `src/config.test.ts` checks that `fs.rs` starts no program and reaches no database, the exact parameters of the three commands (nothing that could be a program or an environment), that the path checks and the save's replace-by-rename are present, and that the commands are registered and called by the frontend client.

## Alternatives rejected
- **A dialog plugin to choose a folder.** It would add a plugin and its permissions to the surface. The folder is a typed path until the app has a reason to take that cost.
- **A root held in Rust and fixed when the user opens a folder.** The webview would be the one asking to open it, so it would protect nothing from a script in the webview.
- **Streaming large files.** The editor holds a file's text in memory, so the limit is a memory limit. Large files are a later decision.
- **Saving by writing in place.** A failure part-way would leave a damaged file. Rename-over costs the old file's hard links, alternate streams, owner and access list (its permissions are kept).

## Consequences
The security of the file commands is the security of the webview, as for the terminal. Every feature that renders file content must be reviewed against ADR 0013 and this one.

Known limits, not decided here:
- The check that a path stays inside the folder is made at one moment; a link swapped in after it is not caught. Saves look at the version again just before the rename, which narrows, not closes, the gap in which another program's write can be lost.
- Nothing watches the files: a change made by another program is found when a save is refused, not before. A watcher like the git panel's could tell the editor.
- A tab is marked unsaved by its first change and stays so after an undo back to the saved text.
- A webview reload loses unsaved edits; the page does not warn.
- There is no way to create, rename or delete a file, or to choose a folder with a window.
- A very large directory (tens of thousands of entries) is read whole before it is cut, so it costs time and memory in proportion.

## Evidence
What was run: the Rust tests against real directories on Windows and on Linux (listing order, skips and cuts, refusals including a junction or link that points outside the folder, text and byte-order-mark handling, saving, conflicts, read-only files, no temporary file left); the component tests against an in-memory stand-in that applies the same version rule; and a run in the real Tauri window against a throwaway project, 26 checks over the real commands (listing, opening, saving byte for byte, CRLF and mark kept, binary and non-UTF-8 files refused with the reason, mixed endings read-only, a conflict reloaded and overwritten, a read-only file refused, a junction out of the folder not followed, 3,000 files drawn a screenful at a time). Not exercised: macOS, a very large directory, a link swapped in during a call, and any attack with injected script.
