# T-088: Explore and Claude artifacts in the sidebar

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-13 · **Closed:** 2026-12-13
- **GitHub Issue:** -

## Summary
Port Claude's own Explore gallery (claude.ai/explore) and Artifacts page (claude.ai/artifacts) into the hub as two items in the sidebar's nav group, after Usage. They are Anthropic's live pages, not a rebuild. They are unrelated to the hub's own side-panel artifacts (changes, files, browsers). Mockup approved by the owner: [explore-artifacts-proposal.html](../../../design/mockups/explore-artifacts-proposal.html).

## Decision
Owner decisions (2026-12-13): port Claude's real Explore (no local-only gallery); native hub screens (option B), not Claude's site in a window; a native screen starts a chat inside the hub; Claude artifacts is the owner's own list; public artifacts carry their code, private ones title and link only; templates start a hub chat with a starter prompt; thumbnails are required.
- **No API exists**, so the hub reads claude.ai's own pages on demand and stores nothing. Explore: a hidden private (cookie-less) webview, one JSON blob. The owner's list: the signed-in webview's page elements.
- **Separate module `src-tauri/src/claude_web/`, not `BrowserState`**, so no agent can read or drive the owner's signed-in Claude session. Own profile folder; navigation limited to Claude's hosts (unit-tested); downloads refused; no IPC.
- **Start chat hands a prepared message to the new-chat screen** instead of re-implementing the model and folder pickers. Other people's code is fenced and labelled untrusted; "Ask every time" is ticked by default.
- **Fallback**: when the data can't be read the screen says "Explore has changed" and offers the claude.ai page in the webview.
- **Public artifact code via `curl.exe`** (no new HTTP dependency: reqwest in the tree has no TLS provider of its own).
- Rejected: skinning the site (option A); a local-only gallery; a public hub gallery; scraping thumbnails' pixels; fetching private artifacts' code (403).
- Differences from the approved mockup: Explore needs no Claude sign-in to browse (the private reader proves it), so the gate is only on Claude artifacts; the Claude artifacts list has no All/Yours/Shared tabs (only the default tab is read) and each row has Start chat and Open actions instead of a detail panel.

## Spike results (2026-12-13, dev copy, signed out)
Owner decision: native cards (option B), and a "Start chat in the hub" from an artifact; both screens sit behind one Claude sign-in.
- `claude.ai/explore` is a JS shell, but the loaded page holds one `<script type="application/json">` blob: `answer.picks.artifacts[]` (47 entries: `id` UUID, `ver`, `viewerPath` `/artifact/<short id>`, `title`, `description`, `icon`, `tint`, `hasThumb`, `listedOn`, `views`, `copies`, `owner.handle`) and `answer.picks.modules[]` (carousel and category lists of ids). Read from the live page by a fixed read-only script: no DOM scraping needed. Unofficial and may change.
- The artifact page shows a viewer plus a cross-origin iframe `https://<id>.frame.claudeusercontent.com/_f/<ver>/` (host = the pick's `id`, path = its `ver`). Fetched anonymously, it returns the artifact's own HTML (about 44 KB of frame runtime, then the author's code, plus large bundled libraries). So the source can be read from the Explore data alone, with no session.
- The dev copy only exposes the main webview on the WebView2 debug port (`WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS`, own `WEBVIEW2_USER_DATA_FOLDER` so it doesn't clash with the release hub); the claude-web webview has its own environment, so it is read through the temporary `claude_web_probe` command.
- Bug found and fixed: closing the webview on unmount raced with React's double mount (the webview was closed right after opening); the close is now delayed and a remount cancels it.
- Signed in (owner, in the dev window): sign-in works in the embedded view. The Artifacts page has **no JSON blob**: its list is rendered into the page. Each artifact is an `<a href="/artifact/<id>?org=<org id>" aria-label="<title>">`, the row text holds the type (Docs, Slides, Sheets, Design, Data, Whiteboard), the date and Private/Shared; tabs All / Yours / Shared with you; a "Make something new" row of templates ("Start with a prompt"); a notice that standalone Claude Design closes on 2026-12-14. So reading the owner's list means reading page elements, which is more fragile than Explore's JSON.
- A private artifact's frame address is a short-lived signed token (`/_t?__frame_t=...`); fetched outside the viewer it returns 403, and so does the unsigned `_f` path. Public Explore artifacts are fetchable anonymously, private ones are not.
- Thumbnails: `<img>` sources on the page are `https://<id>.frame.claudeusercontent.com/_f/<ver>/_thumb.img` (public JPEG, about 200 KB); built from the JSON's `id` and `ver`.
- Not done: private artifacts' code (403 outside the viewer); multi-file artifacts' separate scripts (a bundled, minified `app.js` of 1.3 MB is not useful source and is left out).
- Probe files held the owner's private titles and were deleted after reading.

## Changes
Branch `feat/T-088-explore-claude-artifacts`. Rust: `src-tauri/src/claude_web/{mod.rs,data.rs}`, `src-tauri/src/lib.rs`, `src-tauri/src/browser/mod.rs` (`eval_json` made `pub(crate)`), `src-tauri/tauri.conf.json` (CSP `img-src` adds `https://*.frame.claudeusercontent.com`). UI: `src/claudeweb/{api.ts,ClaudeWebView.tsx,ExploreView.tsx,ClaudeArtifactsView.tsx,ArtifactCard.tsx,StartChatDialog.tsx,prompts.ts,seed.ts}`, `src/components/Sidebar.tsx`, `src/components/ChatView.tsx` (`seed`, `onSeedUsed`), `src/App.tsx`. Mockups: `brain/design/mockups/explore-artifacts-proposal.html` (v1, superseded) and `explore-native-proposal.html` (approved v2). Docs: `ARCHITECTURE.md`.

## Verification
- Local: typecheck, eslint, prettier, `npm run build`, cargo fmt, clippy `-D warnings`, `cargo test` (502 pass, 15 new/changed for `claude_web`).
- Live, dev copy driven through the WebView2 debug port (2026-12-13): Explore read 47 artifacts with groups and thumbnails; detail panel and Start chat dialog; Start chat fetched a real public artifact's code and put a fenced, labelled 17.9 KB message in the new-chat composer with "Ask every time" set; the signed-in Claude artifacts list showed the owner's six artifacts with type, date and access.
- Still to do with the owner: sign-out and sign-in from the gate; Google sign-in; "Show the claude.ai page" fallback; hub dialogs over the screens; idle RAM; packaged-app smoke test; `code-reviewer` (held back while the subagent hang is open).
