# T-059: Keep switched chats under their starting sidebar group

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-12 · **Closed:** 2026-12-12
- **GitHub Issue:** -

## Summary
A chat started in Hub (local/API model) moved to another tool section in the sidebar (such as Antigravity) after switching models. A thread should stay under the sidebar group where it started.

## Cause
`fold_threads` folded a multi-segment thread onto its active (last) segment's `ChatSummary`, so `build_index` and `is_visible_chat` grouped and filtered the thread by `chat.tool` (the active model's tool) rather than the first segment's tool.

## Decision
Keep `chat.tool` as the active segment's tool (for opening, replying, archiving, and deleting) and add an optional `group_tool: Option<Tool>` with `ChatSummary::group()` for sidebar grouping and scratch-folder visibility. `fold_threads` derives `group_tool` from the first segment (`Tool::Hub` when the first segment had a local/API `source`, matching T-058; otherwise `first.tool`) whenever it differs from `c.tool`. `withVia` in `src/chats/api.ts` only regroups unthreaded Claude Code chats so threaded chats keep their starting group.

## Changes
- `src-tauri/src/chats/model.rs`, `threads.rs`, `mod.rs`, `antigravity.rs`, `claude.rs`, `hub.rs`, `runs.rs`, `tests.rs`
- `src/chats/api.ts`
- Branch: `fix/T-059-keep-chat-group`, PR #40
- Commit: `f9f3054` fix: keep switched chats in their starting sidebar group (T-059)

## Verification
- Unit tests in `threads.rs` and `tests.rs` (`cargo test`).
- Live dev-build verification via WebView2 CDP: Hub Ollama chat switched to Antigravity stayed under Hub in `list_chats` and sidebar DOM.
- `npm run format:check`, `npm run lint`, `npm run typecheck`, `npm run build`, `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`.
