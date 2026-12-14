# T-078: Several browser tabs, each belonging to a chat

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-12 · **Closed:** 2026-12-13
- **GitHub Issue:** -
- **PR:** feat/T-078-browser-tabs (draft, builds on T-077)
- **Depends on:** T-077 and T-067 (the browser)

## Summary
The browser is one per app. A person working in two chats, or wanting two pages side by side, has to reuse the single tab.

## Decision
- The Rust side already keeps pages by artifact id, so the limit is only the fixed id. An owner-opened browser gets its own id (`browser:<tab>`); the agent's browser tools keep using the first one (`browser`).
- Tabs after the first are titled "Browser 2", "Browser 3".
- A browser belongs to the chat that opened it and shows only there. Switching chats hides it without closing it.
- The side panel stays mounted (hidden) while closed, so pages keep running.

## Changes
- `src/artifacts/store.ts`: `tab` on the browser spec, `artifactId` returns `browser:<tab>` when set, `openBrowserTab(url?)`, numbered titles.
- `src/App.tsx`: a `browserOwner` map (artifact id to the chat's panel key) set when a browser is asked for; the side panel lists only the browsers of the chat in front, while every browser stays mounted in the host (hidden when it is another chat's). A new chat that becomes a real one keeps its browsers. The `+` menu, the empty panel's Browser launcher and Ctrl+Shift+B call `openBrowserTab`; the agent's browser tools and the header's Artifacts menu still use the single `browser` artifact, which belongs to the chat in front when it opens.

## Verification
- `npm ci`, `npm run typecheck`, `npm run lint`, `npm run format:check`, `npm run build`, and in `src-tauri` `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`: all pass (no Rust changed).
- Browser dev build (mock data), driven with Playwright: two browser tabs ("Browser", "Browser 2") in one chat; a second chat shows an empty side panel; switching back shows both tabs again. Screenshots in `brain/work/tickets/shots/T-078/`.
- Not checked in a real Tauri window: that two pages load and keep running at once, and that a hidden chat's page keeps running. The Rust side was not changed.