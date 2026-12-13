# T-079: Memory rules for browser pages

- **Type:** change
- **Status:** open
- **Opened:** 2026-12-12 · **Closed:** -
- **GitHub Issue:** -
- **Depends on:** T-067

## Summary
A hidden browser page keeps all its memory. With several pages, or one left behind in another chat, that adds up.

## Decision
- **Suspend** a page hidden for 30 seconds (WebView2 `TrySuspend`: scripts and timers stop, memory is trimmed). It resumes when shown, and before an agent tool runs on it.
- **Discard** a page hidden for 10 minutes: close its webview, keep its address; it loads again when its tab is shown.
- **At most three live pages:** opening a fourth discards the one hidden longest.
- **Never** suspend or discard a page that is playing audio.
- The decisions are plain functions (`plan`, `victim`) so they are tested; the WebView2 calls are best effort.

## Changes
Branch `feat/T-079-browser-memory`: `src-tauri/src/browser/memory.rs` (new), `browser/mod.rs` (page state, `mark_shown`, `mark_hidden`, `discard_page`, `make_room`, `create_page`), `lib.rs`.

## Verification
- 7 unit tests on the rules. To add: RAM numbers with one live page, one suspended, one discarded (`scripts/measure-ram.ps1`) and a real-window check of suspend and reload.
