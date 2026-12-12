# T-051: Custom theme per-panel box opacity, sidebar-locked background, and live preview

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-12 · **Closed:** 2026-12-12
- **GitHub Issue:** -
- **PR:** #30 (`571b311`, merged `9df3e80`)

## Summary
When a custom theme places an image or video in the sidebar (or chat / side panel), text can become hard to read against busy artwork, the background layer resizes/shifts when the app window is resized, and the Settings popup covers the main window so the owner cannot see live changes when adjusting Position / Zoom / Dim / Blur.

## Decision
Owner requests (2026-12-12):
1. **Per-panel box opacity (`0–100%`):**
   - Separate opacity sliders in the custom theme editor for **Sidebar**, **Chat area**, and **Side panel**:
     - `sidebarOpacity`: wraps sidebar groups (nav links, `Projects`/`Chats` tree, `Settings`) in rounded `var(--surface-card)` boxes with a subtle border at that opacity when `areas.sidebar` is active.
     - `chatOpacity`: adjusts card/bubble/composer background opacity in `[data-area="chat"]` when `areas.chat` is active.
     - `panelOpacity`: adjusts card background opacity in `[data-area="panel"]` when `areas.panel` is active.
2. **Lock single-panel background to its panel:**
   - When only **Sidebar** is checked (`areas.sidebar && !areas.chat && !areas.panel`), anchor `ThemeBackground` to the sidebar's own rect (`left: 0; top: 0; bottom: 0; width: var(--sidebar-w)`) so resizing the app window horizontally keeps the sidebar image fixed in size and position.
   - Similarly, when only **Side panel** is checked (`areas.panel && !areas.chat && !areas.sidebar`), anchor to the right side panel (`right: 0; top: 0; bottom: 0; width: 300px`).
3. **Live mini front-page preview in Settings → Appearance → Edit theme:**
   - Replace the static `Background` thumbnail above `+ Replace…` with a live 3-column mini front-page preview (`Sidebar` | `Chat area` | `Side panel`) that reflects the theme's background media, `areas`, `dim`, `blur`, per-panel box opacities, `offsetX`, `offsetY`, and `zoom` in real time.
   - Mockup: [mockup.html](../shots/T-051/mockup.html) · [mockup.png](../shots/T-051/mockup.png) (awaiting owner approval before implementation).

## Changes
- `src-tauri/src/store/model.rs`, `tests.rs`, `backgrounds.rs`: added `sidebar_opacity` (`#[serde(default)]` = 0 for legacy themes), `chat_opacity` (default 100), and `panel_opacity` (default 100) to `CustomTheme`, validated `0..=100`, and added backward-compatibility + range tests.
- `src/settings/api.ts`: added `sidebarOpacity`, `chatOpacity`, and `panelOpacity` to `CustomTheme`.
- `src/App.tsx` & `src/components/ThemeBackground.tsx`: passed `sidebarWidth` to `ThemeBackground`; set `--bg-sidebar-box`, `--bg-chat-box`, `--bg-panel-box`, and `data-bg-sidebar-box` on `<html>`; locked single-panel backgrounds (`sidebarOnly` / `panelOnly`) to that panel's own box width instead of spanning the whole window.
- `src/components/Sidebar.tsx` & `src/styles.css`: grouped sidebar sections with `data-sidebar-box` (nav header, Projects/Chats tree, Settings footer) and added token-based `color-mix` opacity rules for `[data-sidebar-box]`, `[data-area="chat"]`, and `[data-area="panel"]`.
- `src/settings/CustomThemes.tsx`: replaced the static background thumbnail in `Editor` with `LiveThemePreview` (live 3-column mini front-page preview), added the **Box opacity** sliders (`Sidebar`, `Chat area`, `Side panel`), and set `sidebarOpacity: 75` on new custom themes.

## Verification
- Rust (`src-tauri/`): `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` (**324 passed, 0 failed, 5 ignored**).
- Frontend: `npm run format`, `npm run typecheck`, `npm run lint`, `npm run format:check`, `npm run build` (all exit `0`).
- Live in the Tauri dev app (`Modernia` Charcoal custom theme, CDP port 9223):
  - `Edit theme` renders `Live preview` above `+ Replace…` and updates both the mini preview and real window live when dragging `Sidebar` Box opacity (`75%`, `../shots/T-051/live-editor-preview.png`).
  - `[data-theme-bg-box]` locks to the sidebar's exact width (`420px` inside a `1280px` window) and all 3 `[data-sidebar-box]` sections render crisp readable fills (`../shots/T-051/live-sidebar-boxes.png`) with zero console errors.
