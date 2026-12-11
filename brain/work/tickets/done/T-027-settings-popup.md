# T-027: Settings as a pop-up card

- **Type:** change
- **Status:** done
- **Opened:** 2026-12-11 · **Closed:** 2026-12-11
- **GitHub Issue:** -

## Summary
Settings was a full page in the main area. The owner asked for a pop-up card like Claude's settings.

## Decision
Mockup approved by the owner on 2026-12-11: a large card over the dimmed app with a section list on the left (Appearance, Build-job workers, Job limits, Providers) and one section at a time on the right. Closes with Esc, the X or a click outside.
- Settings is no longer a `View`; App keeps `settingsSection` (null when closed) and mounts SettingsView only while open, so each opening reads fresh settings and provider status.
- Jobs' "open settings" opens it on Job limits; the sidebar and Ctrl+, on Appearance. Jobs re-reads its limits when the pop-up closes over it.
- Rejected: one scrolling page inside the pop-up (offered; the owner chose one section at a time); reusing `Dialog` (fixed widths and a header/footer layout that don't fit a two-pane card).

## Changes
`src/settings/SettingsView.tsx` (pop-up shell, sections), `src/App.tsx`, `src/components/Sidebar.tsx`, `brain/design/DESIGN.md`. Branch `feat/T-022-sidebar-quota-antigravity`.

## Verification
- Dev UI (mock): sidebar Settings opens it on Appearance; Providers section shows; Esc closes; Ctrl+, opens; a click on the backdrop closes. No console errors.
- npm typecheck, lint, format:check pass.
