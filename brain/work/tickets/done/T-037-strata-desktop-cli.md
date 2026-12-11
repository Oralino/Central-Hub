# T-037: Strata Desktop reads as "not installed"

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-11 · **Closed:** 2026-12-11
- **GitHub Issue:** -

## Summary
With the Strata window open, the new-chat picker said "Strata isn't installed." The Settings and Roster status said the same.

## Cause
`strata::find_strata` looks for `strata.exe`/`strata.cmd` on PATH, in `H:\Strata` and in `H:\Strata\bin`. Strata Desktop installs `strata-desktop.exe` and ships its CLI as `H:\Strata\control\bin\strata.cmd`, a launcher for its bundled Python. None of the searched paths matched.

## Decision
Add `H:\Strata\control\bin\strata.cmd` to the known locations. The status then runs `strata connect claude-code --output json` (read-only, never `--write`) through it, as before. The picker's note for an installed Strata whose server doesn't answer now says what to do: "Strata isn't serving a model. Start one in Strata." Checked on this PC: the desktop app was open, but nothing listened on its model port (127.0.0.1:8080), so that note is correct.

## Changes
- `src-tauri/src/providers/strata.rs` (`find_strata`), `src-tauri/src/chats/runs.rs` (note and test). Branch `feat/T-033-local-api-picker`, PR [#19](https://github.com/Oralino/Central-Hub/pull/19) (merged as `d8921c8`).

## Verification
- `cargo test` (`local_sources…`) and clippy are clean. In the real app, `list_models` reports Strata as "isn't serving a model" instead of "isn't installed".
