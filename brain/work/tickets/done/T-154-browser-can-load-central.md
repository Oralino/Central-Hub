# T-154: A page in the built-in browser may reach Central's own commands

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-23 · **Closed:** 2026-12-23
- **GitHub Issue:** -

## Summary
Found while testing [T-151](../done/T-151-side-panel-redesign.md) in the dev app: a chat's agent opened the app's own address in the built-in browser, and that page could call Central's commands (listing chats worked). An agent, or a page that steers one, should never reach them. Other sites are not affected: they are not the app's own address.

## Cause
The browser's pages are webviews inside the window `main`, and `src-tauri/capabilities/default.json` granted its permissions to that window. Nothing refused the app's own address.

## Decision
All three: grant the permissions to the `main` webview only; refuse a command from any other webview (`main_webview_only` in `lib.rs`); refuse `tauri.localhost`, `ipc.localhost` and `asset.localhost` in the browser. The dev server's localhost port stays open for testing, where the first two apply.

## Verification
In the dev app, 2026-12-23: a page in the built-in browser showing the app's own dev address was refused every command, and Central's own window still worked. A Rust test covers the refused addresses.

In a release build of this branch, 2026-12-23: the browser refused `tauri.localhost`, `ipc.localhost` and `asset.localhost`; a website could not call commands; a website can still frame the app's own page, where every command and plugin command tried was refused.

## Closed
Merged in [PR 145](https://github.com/Oralino/Central-Hub/pull/145). Commits:
- `64c59d3` feat: ask the owner on a card in Antigravity chats, keep Central's commands to its own window (T-140, T-154)
- `bea628c` fix: show one approval card in an Antigravity chat, record T-140 and T-154 (T-140, T-154)
