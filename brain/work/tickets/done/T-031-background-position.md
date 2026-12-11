# T-031: Move and zoom a custom theme's background

- **Type:** change
- **Status:** done
- **Opened:** 2026-12-11 · **Closed:** 2026-12-11
- **GitHub Issue:** -

## Summary
With the background shown only in the chat area, a character or animation at the edge of a video sat behind the solid side panel or sidebar, with no way to bring it into view (owner report, 2026-12-11).

## Decision
Each custom theme gets Sideways and Up/down (−50 to 50% of the window) and Zoom (50 to 200%), plus Reset position, shown once a background is set. Applied as one `translate(x%, y%) scale(z)` transform on the full-window media layer (multiplied by the 1.05 blur scale). Zoom below 100% fits the whole picture, leaving the base colour around it. Stored as `offsetX`, `offsetY`, `zoom` on the theme; themes saved before default to 0, 0, 100.
- Rejected for now: sizing the media to the chosen areas automatically (less control, and the owner asked for moving it).

## Changes
`src-tauri/src/store/model.rs` (fields, limits, validation), `store/tests.rs`, `store/backgrounds.rs` (test literal), `src/settings/api.ts`, `src/settings/CustomThemes.tsx` (Position rows, Reset, `RangeRow` min), `src/components/ThemeBackground.tsx`, `brain/design/DESIGN.md`, `COMPONENTS.md`. Branch `feat/T-022-sidebar-quota-antigravity`.

## Verification
- Store test `background_position_defaults_and_limits`: old themes load as 0/0/100; ±50 and 50/200 accepted, one past each refused. Store tests, fmt and clippy pass; typecheck, lint, format:check pass.
- Dev UI (mock): a test picture with a square on its right edge (hidden behind the side panel) moved into the chat area with Sideways −30% and Zoom 80%; transform `translate(-30%, 0%) scale(0.8)`. No console errors.
