# T-030: Custom themes with an image, GIF or video background

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-11 · **Closed:** 2026-12-11
- **GitHub Issue:** -

## Summary
Let people make their own themes, for example a picture, GIF or looping video behind the chat.

## Decision
Mockup approved by the owner on 2026-12-11, with two owner answers: several named custom themes can be saved, and each theme chooses where its background shows (chat area, sidebar, side panel, any mix).
- A custom theme: id, name, base colours (Dark, Warm dark, Charcoal or Light), an optional background file (image: PNG, JPG, WebP, GIF; video: MP4, WebM; looped and muted), Dim 0 to 90%, Blur 0 to 20 px, and the areas it shows in. Saved in `settings.json` (`customThemes`, plus `activeCustomTheme` when `theme` is `custom`).
- The file is copied into the hub's own folder (`<app data>/backgrounds/<random id>.<ext>`, at most 200 MB) by a Rust command after checking its extension and size; the original is never used again. The webview reads it through Tauri's asset protocol, scoped to that folder only. Deleting the last theme that uses a file deletes the file.
- Rendering: one full-window media layer behind the app; each chosen area becomes see-through with a wash of its own background colour at the Dim strength, so text stays readable; cards, bubbles and the composer keep their own fills. A video pauses while the window is hidden and shows a still frame when the system asks for reduced motion.
- Rejected: sending file bytes over IPC (a video can be hundreds of MB); an unscoped asset protocol (would expose any file on disk to the webview).

## Changes
Branch `feat/T-022-sidebar-quota-antigravity` (uncommitted).
- Rust: `store/model.rs` (`ThemeMode::Custom`, `CustomTheme`, `ThemeBackground`, `ThemeAreas`, `customThemes`, `activeCustomTheme`, validation), new `store/backgrounds.rs` (`import_theme_background`, `delete_theme_background`, `theme_background_path`, cleanup of unused files on save), `store/mod.rs`, `store/tests.rs`, `lib.rs` (commands).
- Config: `Cargo.toml` feature `protocol-asset`; `tauri.conf.json` assetProtocol scope `$APPDATA/backgrounds/*` and CSP `media-src 'self' asset: http://asset.localhost`.
- UI: `theme.ts`, `components/ThemeBackground.tsx`, `settings/CustomThemes.tsx`, `settings/useBackgroundUrl.ts`, `settings/api.ts`, `settings/devMock.ts`, `settings/SettingsView.tsx`, `App.tsx`, `styles.css`, `data-area` hooks on Sidebar, ContextPanel and the main column of each view.

## Verification
- `cargo fmt`, `cargo clippy --all-targets -- -D warnings`, `cargo test` (store and backgrounds tests: rules, round trip, traversal names, size and extension limits, cleanup) pass; `npm run typecheck`, `lint`, `format:check` pass.
- Checked by the owner in the running dev app (picker, file access, background shown). Not yet checked in a packaged build.
- Known limit: under reduced motion a GIF or animated WebP keeps animating; browsers cannot pause an `<img>`. Only video is held on its first frame.
- Owner checked it in the running dev app on 2026-12-11 with a real file: it works. Follow-up: move and zoom the background (T-031).
