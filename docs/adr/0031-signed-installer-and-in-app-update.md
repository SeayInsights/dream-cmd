# 0031 — Signed installer and in-app update

Status: proposed (2026-12-27). Needs the owner's answers to the questions at the end before any code is written.

## Context
What exists today (read from the repo, not assumed):
- The `release` job in `.github/workflows/ci.yml` runs `tauri-action` on a `v*` tag or a manual run, on `windows-latest`, and makes a **draft** GitHub release. It already passes `TAURI_SIGNING_PRIVATE_KEY` and its password, but `tauri.conf.json` has no `plugins.updater` section and the app has no updater plugin, so those secrets sign nothing that is checked.
- `bundle.targets` is `"all"`; there is no Windows code-signing configuration, so the installer is unsigned and Windows SmartScreen warns.
- The webview has no permissions on purpose (`capabilities/default.json`), and the app reaches the system only through its own Rust commands.

The review (item 47) found that people must reinstall by hand and see a SmartScreen warning.

## Decision (proposed)
1. **Two different signatures.** The Windows code-signing certificate makes the *installer* trusted by SmartScreen. The Tauri updater key makes the *update* trusted by the running app. They are separate, and both are needed for a good experience; either can come first.
2. **The update runs from Rust, not the webview.** Use `tauri-plugin-updater`, but call it only from two app commands, `update_check` and `update_install`, so the webview stays at zero permissions. `update_check` returns the version and notes; it installs nothing.
3. **The owner says yes every time.** No silent install. The window shows "Version X is available" with the notes and an Install button. The Rust side refuses `update_install` while any session is running or an approval is waiting, and says so, because restarting ends the agents' processes.
4. **The public key is in the app, the private key is in CI only.** The app embeds the updater public key; an update whose signature does not verify is dropped and reported, never installed. The check is the plugin's; we add a test that a bad signature leaves the installed version alone.
5. **Where updates are served:** GitHub release assets plus the `latest.json` the action produces, over HTTPS. The draft release must be published for the endpoint to serve it, so publishing a release is the act that ships an update.
6. **No telemetry.** The check sends only what an HTTPS request carries (the version in the URL is enough). The Data and privacy page lists the update check as one of the services the app calls.

## Rejected
- *Auto-install in the background:* ends running agents without asking.
- *A custom update server:* more to run and secure than serving release assets.
- *Webview-side updater plugin with permissions:* breaks the empty-permission rule (ADR 0013, 0014 rest on it).

## Consequences
- This is the trust path of the app (what code it runs next), so the work is **hard track**: a failing test first (bad signature is refused; install is refused while a session runs), then independent review.
- A real signing certificate costs money and a hardware token or a cloud signing service; this ADR does not choose one.
- Until it is built, the app is updated by hand from the draft release.

## Questions for the owner
1. Which Windows signing route: an OV/EV certificate, or Azure Trusted Signing, or defer and ship the updater first?
2. Who holds the updater private key and its backup? (The CI secret exists already; has the key pair been generated, and is the public half recorded?)
3. Is "GitHub releases of `SeayInsights/dream-cmd`" the right place to serve updates, and is that repository staying private? (A private repository cannot serve updates to the app without a token, which the app must not carry.)
4. One channel, or a separate pre-release channel?
