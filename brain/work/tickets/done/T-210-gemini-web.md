# T-210: Embedded Gemini web view in the sidebar

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-28 · **Closed:** 2026-12-29
- **GitHub Issue:** -

## Summary
Add an embedded `gemini.google.com` view under a "From Google" section in the sidebar so the owner can use their separate consumer Gemini web quota inside Central without spending Antigravity quota. Mockup approved by the owner with Option B (separate "From Google" sidebar section): [gemini-web-proposal.html](../../../design/mockups/gemini-web-proposal.html).

## Decision
- **Central's own chat on top of Google's page** (owner, 2026-12-28, mockup [gemini-chat-native.html](../../../design/mockups/gemini-chat-native.html)): the owner types and reads in Central; `page.js` reads Google's page and passes on what they do. Google's page stays one click away ("Show Google's page"). The owner accepted the risk that Google's terms forbid automated access against its `robots.txt` and that a page redesign can break it. Rejected: the official Gemini API, which doesn't use the web quota.
- **Limits that follow from it**: a message leaves only on the owner's Send or Enter, only to the chat on screen, and is never retried by itself; no agent tool reaches the page; no chat is stored in Central.
- **The page is parked outside the window, not hidden**: a hidden webview pauses Google's animations, and then a finished reply never gets its "Redo" button.
- **Gemini's menu in the right column** (owner, 2026-12-28, mockup [gemini-chat-menu.html](../../../design/mockups/gemini-chat-menu.html)): Search chats, Agent, Library, Images, Scheduled, Students, More (Customize, Videos, Labs) and notebooks open Google's own page in the middle, with the column kept; chats stay Central's own screen, also when picked in Google's search. Central's own version of each section was rejected for now: each is a separate build that breaks with Google's page.
- **Not drawn by Central in this version**: uploads, generated images and other rich items (a line points to Google's page), and formulas (shown as LaTeX source).
- **Isolated WebView2 child webview (`src-tauri/src/gemini_web/mod.rs`), matching `claude_web/`**: own profile folder (`<app data>/gemini-web-profile`), kept out of `BrowserState` so agents cannot see or drive the owner's Google session. No Tauri IPC, no cookie extraction, no downloads, navigation restricted to Gemini and Google auth hosts (unit-tested); external links open in the default browser.
- **Separate "From Google" sidebar box (Option B, approved by owner 2026-12-28)**: sits below "From Claude" with a `Gemini` item (`sparkle` icon).
- **Toolbar and fallback states**: Back, Forward, Reload, address pill, New chat (`gemini.google.com/app`), and Open in browser. Shows a hub-drawn sign-in card on `accounts.google.com` and a fallback card if Google redirects to `/signin/rejected` or `/v3/signin/rejected`. Hides whenever a hub overlay (dialog, menu, listbox, popover, toast) opens and closes 400 ms after unmounting to stay within the 200 MB idle RAM budget.
- **Phone policy (T-187)**: all `gemini_web_*` commands are marked desktop-only (`PC_SCREEN`) in `src-tauri/src/phone/policy.rs`. No phone screen is added because phones already have the Gemini app and browser, and desktop child webviews do not exist on the phone UI.
- **Rejected**: reverse-engineered cookie-scraping / `batchexecute` clients (unsanctioned, breaks on Google changes, violates Central's isolated-session model); merging into a single "Web" sidebar box (owner picked Option B).

## Changes
Branch `feat/T-210-gemini-web`, PR [#181](https://github.com/Oralino/Central-Hub/pull/181), merged as `4ba8474`. Commits: `b2089a6`, `8b9e9ce`, `30bd2ca`, `b037e39`, `79e935e`, `1e5aef6`, `682f19b`, `fdc5a6d`, `301e3c4`, `997cba8`.
- Rust: `src-tauri/src/gemini_web/mod.rs`, `src-tauri/src/lib.rs`, `src-tauri/src/phone/policy.rs`.
- UI and tests: `src/geminiweb/{api.ts,urls.ts,GeminiWebView.tsx}`, `src/components/Sidebar.tsx`, `src/App.tsx`, `tests/geminiweb/urls.test.ts`.
- Mockup and docs: `brain/design/mockups/gemini-web-proposal.{html,png}`, `brain/design/DESIGN.md`, `brain/engineering/ARCHITECTURE.md`, `brain/work/TASKS.md`.

- Native chat: `src-tauri/src/gemini_web/{page.js,chat.rs,mod.rs}`, `src/geminiweb/{chat.ts,useGeminiChat.ts,GeminiChatScreen.tsx,GeminiTranscript.tsx,GeminiComposer.tsx,GeminiWebView.tsx,api.ts}`, `src/App.tsx`, `tests/geminiweb/{page,chat}.test.ts`.

- Menu: `src/geminiweb/GeminiPanel.tsx` (new) and the files above, `src/ui/NavItem.tsx` (`expanded`).

## Verification
### Menu and notebooks (2026-12-28)
- Checks: typecheck, lint, format, build, 264 unit tests, `cargo fmt --check`, clippy, `cargo test` (1,242 passed).
- Dev app, signed in, titles neither printed nor shown: Agent, Library, Images, Scheduled, Students, Customize, Videos, Labs and a notebook open Google's page; Search opens Google's pop-up and a picked result opens in Central; back arrow; fast switching between sections and a chat; list and titles stay while a section is open; narrow view (960 px, emulated) with the menu in the header.
- Review: QA and Reviewer (Gemini Hydrogen, `hub-672431f9c86f`). Fixed: a possible flash of "Gemini's page has changed" after a long search; the old chat's messages standing under the new title during a switch.
- Not tested: New notebook (same code path as the others), making an image or notebook on Google's page.

### Native chat (2026-12-28)
- Checks: typecheck, lint, format, build, 259 unit tests, `cargo fmt --check`, clippy, `cargo test` (1,241 passed).
- Dev app, signed out in a throwaway browser folder: sending with real typing, streaming, table, code and formula, model list, Try again, Stop, a message with line breaks and HTML-like text, Continue in a Central chat, a Google dialog blocking a send (nothing sent, message kept), a missing message box ("Gemini's page has changed", message kept), leaving during a reply (the page closes when it ends).
- Dev app, signed in, chats opened read-only and nothing of them printed: chat list, opening three chats, Load older messages (10 to 20 to 21, place kept), returning to the same chat, picking a model and back. Two short test messages went to two new chats ("Central Test Response" and one more), with the owner's offer to test signed in.
- Narrow (960 x 640, emulated) and light theme: header fixed to fit. Idle: about 2% of one core and 400 MB while the view is open, freed on leaving.
- Review: QA and Reviewer (Gemini Hydrogen, `hub-407e338b1d9f`, follow-up `hub-e9d32cbd67cb`). Fixed: a message sent right after switching chats could reach the previous chat; a late close could close a page just reopened; a missing focus ring; `||` in table code. Skipped: message keys (one extra redraw). Both bugs retested in the dev app.
- Not tested: signing in from Central's card through to the end, dictation, a chat with images or files, Gemini's usage-limit message.

### Web view (first part)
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
