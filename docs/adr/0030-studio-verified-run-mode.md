# 0030 — Studio-Managed Verified Run Mode (`ds verified-run`)

Status: proposed (2026-12-26).

## Context
Work orders `4e5b2f76`–`2aa60973` introduce an optional Studio-managed verified run mode inside Dream Command when Dream Studio's `ds verified-run` interface is installed and compatible (currently `--interface-version 2`). (Numbered `0030` because `0024` is already `0024-timeline-read-contract.md`.)

## Decisions
1. **Versioned CLI/JSON interface:** Dream Command probes `ds verified-run --interface-version 2 capabilities` before enabling Studio-managed runs. If `ds` is absent or returns `unsupported_interface_version`, Dream Command reports Studio-managed runs unavailable and continues running native local sessions unaffected (`3e5debdd`).
2. **Read & control through Dream Studio only:** Run listing (`list`), live events/evidence/verdict (`show`), starting (`start`), gate waivers (`approve`), and branch promotion (`promote`) go exclusively through `ds verified-run --interface-version 2` (`commands/verified_run.rs`).
3. **Provider coverage gaps shown explicitly:** The `StudioRunPanel` displays `coverage_gaps` and `providers_not_implemented` from `capabilities` (e.g., Codex unavailable) rather than hiding them.
4. **Workspace isolation:** Dream Command's git/merge lane never merges a Studio-managed run workspace (`ds verified-run marker <path> --json`); promotion is always a request answered by `ds verified-run promote`.
