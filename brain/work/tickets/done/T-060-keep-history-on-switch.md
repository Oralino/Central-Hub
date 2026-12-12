# T-060: Keep prior chat history visible while a switched model runs

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-12 · **Closed:** 2026-12-12
- **GitHub Issue:** -

## Summary
After switching models in an open chat (e.g. Antigravity Sonnet to Gemini) and sending a follow-up prompt like "continue", the conversation history above the prompt disappeared until the switched run finished.

## Cause
1. When the switched session was adopted (`adoptSwitchedChat` -> `onOpenChat`), `currentChatKey` changed to the new segment's key, and the `[currentChatKey]` reset effect in `ChatView` unconditionally set `transcript` to `null`.
2. The transcript-loading effect skipped loading whenever `waitingForNew` (`chat.isNew && live.doneCount === 0`) or `running` was true, so the prior messages remained hidden for the entire run (and also if the user navigated away and back to a running chat).
3. On the Rust side, `ChatsState::transcript` required `self.summary(tool, id)` to exist before returning a multi-segment stitched transcript, which could fail right after `Started` before the new segment's session file was flushed to disk.

## Decision
- Track same-thread adoption in `ChatView` (`adoptedKeyRef`) so the `[currentChatKey]` effect preserves the loaded prior messages in place while refreshing the active tool/model metadata (and keeping any draft or reset state).
- Restrict `waitingForNewTranscript` to brand-new unthreaded chats (`waitingForNew && !hasThread`), and allow loading a running chat's transcript whenever no transcript is loaded for the current key yet, trimming any duplicate trailing in-flight turn (`trimInFlightTranscript`) so `live.items` doesn't duplicate the prompt.
- Guard the "can't continue" banner with `!running` so the composer and Stop button stay visible during an active run.
- Allow `ChatsState::transcript` to return `stitched_transcript` for multi-segment threads even when `summary` is `None` (mid-flush), reporting `can_continue: true` until flushed.

## Changes
- `src/components/ChatView.tsx`
- `src-tauri/src/chats/mod.rs`, `src-tauri/src/chats/tests.rs`
- Branch: `fix/T-060-keep-history-on-switch`, PR #41
- Commit: `02cc3a4` fix: keep prior chat history visible while a switched model runs (T-060)

## Verification
- Unit test `stitched_transcript_loads_before_switched_segment_flushes` and full `chats` test suite (`cargo test --lib chats`).
- `npm run format:check`, `npm run lint`, `npm run typecheck`, `npm run build`, `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`.
