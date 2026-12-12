# T-052: Close to system tray option

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-12 · **Closed:** 2026-12-12
- **GitHub Issue:** -
- **PR:** #31 (`44b0627`, merged `7c05b9f`)

## Summary
Add an option to hide Central Hub to the Windows system tray (near the clock) instead of quitting when clicking the window close button (`X`).

## Decision
Owner decisions (2026-12-12):
1. **Tray behavior:** Clicking `X` when enabled hides the main window to the Windows system tray and drops WebView2 memory target to low, leaving background runs/jobs active. Left-clicking the tray icon or picking **Open Central Hub** from the tray menu restores and focuses the window; picking **Quit** exits the app.
2. **Default & location:** Enabled by default (`true`), exposed as a **Close to system tray** toggle in a new **General** section in Settings (first section).

## Changes
- `src-tauri/Cargo.toml`: enabled `tray-icon` on `tauri`.
- `src-tauri/src/store/model.rs`, `mod.rs`, `tests.rs`: added `CloseToTray(pub bool)` (defaults `true` both in `AppSettings::default()` and for legacy `settings.json` without `closeToTray`), exposed `close_to_tray` on `AppSettings`, and added `close_to_tray_defaults_true_and_roundtrips`.
- `src-tauri/src/memory.rs`: extracted `set_window_low_memory` so minimize/restore and hide-to-tray/restore share WebView2 low-memory toggling.
- `src-tauri/src/tray.rs` (new) & `src-tauri/src/lib.rs`: added `setup_tray` (system tray icon + `Open Central Hub` / `Quit` menu + left-click restore), `show_main_window`, and `on_close_requested` (calls `api.prevent_close()`, `window.hide()`, and sets WebView2 low memory when `close_to_tray` is enabled).
- `src/settings/api.ts`, `devMock.ts`, `SettingsView.tsx`: added `closeToTray: boolean`, added the **General** section (`initialSection = "general"`, first in `SECTIONS`), and added the **Close to system tray** `Toggle` card.

## Verification
- Rust (`src-tauri/`): `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` (**325 passed, 0 failed, 5 ignored**).
- Frontend: `npm run format`, `npm run typecheck`, `npm run lint`, `npm run format:check`, `npm run build` (all exit `0`).
- Live dev app (`central-hub.exe`): owner verified hide-to-tray on `X`, tray restore, and **Quit**.

