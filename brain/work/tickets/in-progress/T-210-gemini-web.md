# T-210: Embedded Gemini web view in the sidebar

- **Type:** feature
- **Status:** in progress
- **Opened:** 2026-12-28 · **Closed:** -
- **GitHub Issue:** -

## Summary
Add an embedded `gemini.google.com` view under a "From Google" section in the sidebar so the owner can use their separate consumer Gemini web quota inside Central without spending Antigravity quota. Mockup approved by the owner with Option B (separate "From Google" sidebar section): [gemini-web-proposal.html](../../../design/mockups/gemini-web-proposal.html).

## Decision
- **Isolated WebView2 child webview (`src-tauri/src/gemini_web/mod.rs`), matching `claude_web/`**: own profile folder (`<app data>/gemini-web-profile`), kept out of `BrowserState` so agents cannot see or drive the owner's Google session. No Tauri IPC, no cookie extraction, no downloads, navigation restricted to Gemini and Google auth hosts (unit-tested); external links open in the default browser.
- **Separate "From Google" sidebar box (Option B, approved by owner 2026-12-28)**: sits below "From Claude" with a `Gemini` item (`sparkle` icon).
- **Toolbar and fallback states**: Back, Forward, Reload, address pill, New chat (`gemini.google.com/app`), and Open in browser. Shows a hub-drawn sign-in card on `accounts.google.com` and a fallback card if Google redirects to `/signin/rejected` or `/v3/signin/rejected`. Hides whenever a hub overlay (dialog, menu, listbox, popover, toast) opens and closes 400 ms after unmounting to stay within the 200 MB idle RAM budget.
- **Phone policy (T-187)**: all `gemini_web_*` commands are marked desktop-only (`PC_SCREEN`) in `src-tauri/src/phone/policy.rs`. No phone screen is added because phones already have the Gemini app and browser, and desktop child webviews do not exist on the phone UI.
- **Rejected**: reverse-engineered cookie-scraping / `batchexecute` clients (unsanctioned, breaks on Google changes, violates Central's isolated-session model); merging into a single "Web" sidebar box (owner picked Option B).

## Changes
Branch `feat/T-210-gemini-web`.
- Rust: `src-tauri/src/gemini_web/mod.rs`, `src-tauri/src/lib.rs`, `src-tauri/src/phone/policy.rs`.
- UI and tests: `src/geminiweb/{api.ts,urls.ts,GeminiWebView.tsx}`, `src/components/Sidebar.tsx`, `src/App.tsx`, `tests/geminiweb/urls.test.ts`.
- Mockup and docs: `brain/design/mockups/gemini-web-proposal.{html,png}`, `brain/design/DESIGN.md`, `brain/engineering/ARCHITECTURE.md`, `brain/work/TASKS.md`.

## Verification
- Checks: `npm run format:check`, `npm run lint`, `npm run typecheck`, `npm test` (including new `tests/geminiweb/urls.test.ts`), `npm run build`, `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` (1,237 passed, 0 failed, including 3 new `gemini_web` host-allowlist tests and `phone::policy::tests::every_command_has_a_phone_decision`).
- Dev app (`npm run dev:debug` + `scripts/cdp/cdp.mjs`):
  - Verified "From Google" sidebar section appears below "From Claude" with `Gemini`.
  - Clicked `Gemini`: mounted toolbar (`Back`, `Forward`, `Reload`, `gemini.google.com/app` pill, `New chat`, `Open in browser`) and created `<app data>/gemini-web-profile`.
  - Live `gemini.google.com/app` rendered inside the child WebView2; attempting Tauri IPC from inside the child webview was rejected (`gemini_web_go not allowed. Plugin not found`).
  - Verified `gemini_web_go` happy paths (`reload`, `new_chat`) and error path (`nope` -> `Unknown action: nope.`), plus `gemini_web_bounds` hide/show.
  - Verified Settings dialog opens and closes cleanly over the view; switching to `Usage` closed the child webview after 400 ms (`json/list` no longer listed it) and switching back reopened `gemini.google.com/app`.
  - Clicked Gemini's `Sign in` button inside the child webview: navigated cleanly to `https://accounts.google.com/v3/signin/identifier` (not rejected).
  - Stopped cleanly via `npm run dev:debug:stop`.
- Review: Codex Reviewer (GPT-6-Luna, `hub-9d0f52644402` and follow-up `hub-6ea167d839c7`) reviewed the diff and QA searches; tightened `GOOGLE_AUTH_PATHS` to require exact/segment boundaries (fixed lookalike-path match), ran `git ls-files ".env*"` (none), and left no open issues.
- Live owner sign-in test (2026-12-28): owner signed into Google inside WebView2 successfully; clicking "Skip" on the post-login interstitial previously opened the external browser because Google's post-login auth redirect host was outside `HOSTS`, fixed by adding `one.google.com`, `apis.google.com`, `id.google.com`, `myactivity.google.com`, and exact/segment-bounded Google auth paths on `google.com` / `www.google.com`.
- Not tested: live `/signin/rejected` redirect (unit-tested in `tests/geminiweb/urls.test.ts`), light theme, and resizing to 600px window height.
