# T-107: Choose the default team in the Roster tab

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-14 · **Closed:** 2026-12-14
- **GitHub Issue:** -

## Summary
The Roster tab had no way to pick which team (roster preset) new jobs start from; the first preset was always used.

## Decision
New app setting `defaultRosterId` (settings.json). A "Default team" switch in the Roster header makes the shown preset the default; it cannot be switched off, only replaced, so one team is always the default. A missing or deleted id falls back to the first preset. `App.tsx` moves the default to the front of the roster list, which Start job and the Home panel already use as their starting entry. Rejected: a flag on each preset (would need a migration of rosters.json and care for built-in presets).

## Changes
- Merged in PR #102 (2026-12-14).
`src-tauri/src/store/model.rs`, `src/App.tsx`, `src/roster/RosterView.tsx`, `src/settings/{api.ts,devMock.ts,SettingsView.tsx}`. Branch `feat/T-107-default-team`.

## Verification
Run: typecheck, prettier, `cargo fmt --check`, `cargo test` (803 passed).
Not run (owner waived, 2026-12-14): dev-app test through the debug port, `qa-checker`, `code-reviewer`, lint, clippy. No new automated test.
