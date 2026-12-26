# T-173: With a browser page open, Central couldn't find its own window

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-26 · **Closed:** 2026-12-26
- **GitHub Issue:** -

## Summary
While the built-in browser had a page open (even one in another tab):
- Windows notifications showed although Central was the window in front;
- the tray icon, its "Open Central" item and a clicked notification did nothing, so a window closed to the tray couldn't be brought back;
- minimising or closing to the tray didn't lower the app's memory use.

Found while testing notifications for [T-171](T-171-late-job-status.md). Older than that branch.

## Cause
All of them used Tauri's `get_webview_window("main")`, which returns nothing when a window holds more than one webview. The browser's pages are extra webviews of the main window.

## Decision
Use `get_window("main")` for the window and `get_webview("main")` for the app's own webview. `src-tauri/clippy.toml` refuses the old calls, so CI catches a new one.

## Changes
Branch `feat/T-170-open-project-html`. `notify/mod.rs`, `tray.rs`, `memory.rs`, `src-tauri/clippy.toml` (new).

PR https://github.com/Oralino/Central-Hub/pull/160. Commits:
- `1f59e5c` fix: Central finds its own window while a browser page is open (T-173)

## Verification
- **Dev app, 2026-12-26, with a page open in the browser:** before the fix a job's prompt gave a notification while Central was in front; after it, none. Clicking a real notification while Central was minimised restored it, brought it to the front and sent the "open this job" event once.
- **Lint guard:** clippy refused a test call of `get_webview_window`.
- **Not tested in the app:** the tray icon and its menu (same function as the clicked notification), closing to the tray, and the memory level.
- **Checks:** `cargo test` (1129 passed), clippy with warnings as errors and `cargo fmt --check` pass. Reviewed by GPT-6-Luna (Codex): no findings.
