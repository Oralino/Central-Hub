# T-029: Charcoal theme (Claude desktop dark palette)

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-11 · **Closed:** 2026-12-11
- **GitHub Issue:** -

## Summary
Warm dark (T-028) was not the palette of the Claude desktop app the owner uses. The owner asked for another theme that matches it 1 for 1, keeping Warm dark.

## Decision
- Values read from claude.ai's own CSS variables (`--cds-surface-1` #191919, `--cds-surface-sidebar` #1f1f1f, `--cds-surface-popover` #303030, `--cds-bg-user-message` white 5%, `--cds-text-primary` / `-secondary` / `-placeholder`, `--cds-border-line`, accent #257de0 / #6aabf1, clay #d97757) with the owner signed in, and confirmed against pixels of the owner's Claude window (main #191919, sidebar #1f1f1f, user bubble #252525, composer #303030).
- Translucent whites are kept as rgba so they blend exactly as in Claude. Where the hub has one token for two Claude roles, the more visible one wins: `surface-raised` is the 5% user-bubble wash (Claude's selected sidebar row is 15%, so the hub's selection is subtler); `surface-card` is the composer's #303030.
- Named "Charcoal", not after the product (as with T-028). Applied as `dark` plus `charcoal`, like Warm dark; `theme.ts` now handles dark variants generically.

## Changes
`brand/tokens.json` ("charcoal" values), `brand/tokens.css`, `src/styles.css`, `src/theme.ts`, `src/settings/api.ts`, `SettingsView.tsx`, `src-tauri/src/store/model.rs`, `store/tests.rs`, `brain/design/DESIGN.md`. Branch `feat/T-022-sidebar-quota-antigravity`.

## Verification
- Dev UI (mock): `<html>` gets `dark charcoal`; computed `--bg` #191919, sidebar rgb(31,31,31), user bubble rgba(255,255,255,0.05) (#252525 on #191919), composer rgb(48,48,48). No console errors.
- Store serde test covers `"charcoal"`. typecheck, lint, format:check, cargo fmt, clippy, store tests pass.
