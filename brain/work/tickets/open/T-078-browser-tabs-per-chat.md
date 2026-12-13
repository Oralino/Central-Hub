# T-078: Several browser tabs, each belonging to a chat

- **Type:** feature
- **Status:** open
- **Opened:** 2026-12-12 · **Closed:** -
- **GitHub Issue:** -
- **Depends on:** T-077 and T-067 (the browser)

## Summary
The browser is one per app. A person working in two chats, or wanting two pages side by side, has to reuse the single tab.

## Decision
- The Rust side already keeps pages by artifact id, so the limit is only the fixed id. An owner-opened browser gets its own id (`browser:<tab>`); the agent's browser tools keep using the first one.
- Tabs after the first are titled "Browser 2", "Browser 3".
- A browser belongs to the chat that opened it and shows only there. Switching chats hides it without closing it.
- The side panel stays mounted (hidden) while closed, so pages keep running.

## Changes
Branch `feat/T-078-browser-tabs`: `artifacts/store.ts` (`openBrowserTab`, ids, titles), the side panel's host and owner map in `App.tsx`.

## Verification
- Browser dev build: two tabs, a second chat with none. To add: screenshots, and a real-window check of two pages loading.
