# T-079: Memory rules for browser pages

- **Type:** change
- **Status:** done
- **Opened:** 2026-12-12 · **Closed:** 2026-12-13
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
Branch `feat/T-079-browser-memory`, on top of the unified browser (T-067):
- `src-tauri/src/browser/memory.rs` (new): the rules as plain functions (`plan` for suspend and discard, `victim` for the three-page cap), a sweep thread every 15 s, and the best-effort WebView2 calls (suspend, resume, audio check).
- `src-tauri/src/browser/mod.rs`: `Page` gets `hidden_since`, `suspended`, `last_shown`; `Inner.discarded` keeps the address of a discarded page; `BrowserState` gets `snapshot`, `mark_shown`, `mark_hidden`, `suspend_page`, `discard_page`, `make_room`; `current()` wakes a suspended page before an agent tool runs; `browser_open` is split into the existing-page branch and `create_page`; `browser_bounds` brings a discarded page back when its tab is shown; `browser_close` forgets the discarded address.
- `src-tauri/src/lib.rs`: one line starting the sweep (`browser::start_memory_rules`).
No frontend change.

## Verification
- 7 unit tests on the rules (`cargo test`), plus `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, and the frontend checks (`npm run typecheck`, `lint`, `format:check`, `build`).
- Not verified: the WebView2 calls (`TrySuspend`, resume, audio state) were not run in a real window, so suspend, reload and the audio exemption are untested end to end.
- Not measured: RAM numbers with one live, one suspended and one discarded page (`scripts/measure-ram.ps1`). No saving is claimed yet.
