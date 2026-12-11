# T-028: Warm dark theme

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-11 · **Closed:** 2026-12-11
- **GitHub Issue:** -

## Summary
The owner finds the pure-black dark theme too dark and asked for a dark theme in the colours of Claude's dark mode, while keeping the current dark for those who like it.

## Decision
Mockup approved by the owner on 2026-12-11; named "Warm dark" rather than after another product.
- A fourth theme choice (System, Light, Dark, Warm dark); Dark stays the default.
- Implemented as the `dark` class plus a `warm` class: a `.dark.warm` block in `src/styles.css` (and `brand/tokens.css`) overrides all 34 colour and 3 shadow tokens, so every `dark:` style and component keeps working with no per-component changes. Values: warm charcoal surfaces (#262624 / #1f1e1d / #30302e / #3a3936), cream text (#faf9f5, secondary #c2c0b6, muted #9c9a92), clay accent #d97757, softer state colours.
- `ThemeMode::Warm` (`"warm"`) is persisted in settings.json.
- Rejected: a separate `.warm` theme without `dark` (every `dark:` utility would need a twin).

## Changes
`brain/design/brand/tokens.json` ("warm" values), `brand/tokens.css`, `src/styles.css`, `src/theme.ts`, `src/settings/api.ts`, `src/settings/SettingsView.tsx`, `src-tauri/src/store/model.rs`, `store/tests.rs`, `brain/design/DESIGN.md`. Branch `feat/T-022-sidebar-quota-antigravity`.

## Verification
- Dev UI (mock): choosing Warm dark sets `dark warm` on `<html>` and `--bg` #262624; Settings, sidebar, chat (Markdown reply, code box, link in clay) and context panel all switch. No console errors.
- Store serde test covers `"warm"`. npm typecheck, lint, format:check; cargo fmt, clippy and store tests pass.
