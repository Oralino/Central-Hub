# T-217: A reply's time moves to the next short reply

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-31 · **Closed:** 2026-12-31
- **GitHub Issue:** -

## Summary
A reply shows "Done in 28s, 2 steps". Send a short message that is answered in under 5 seconds: the first reply loses its time, and the short one shows "Done in 28s". Seen while testing T-215.

## Cause
`clearItems` in `src/chats/liveRuns.ts` keeps only the newest "worked" line, because the history doesn't hold it, and `groupReplies` puts it under the last reply. A reply under 5 seconds without steps adds none, so the older line stayed and landed under it. Every other new reply also took the time away from the one before.

## Decision
- **Central's core keeps every reply's time** in `<app data>/chat-times.json` (`src-tauri/src/chats/times.rs`), as no tool's history says it. `RunForwarder::save_time` writes it before the reply's end reaches the view; `times::place` puts it on the message that reply answered: the last one sent before it ended. So the times survive a restart, and the phone has them too (owner, 2026-12-31).
- `groupReplies` takes the time from the history. The one "worked" item kept in the live items is only for the side panel, so it can't land under another reply.
- Same rule as before for what shows: a reply under 5 seconds without steps has no time.
- Plain chats now save when a message was sent (`atMs`), which the match needs. Claude Code, Codex and Antigravity histories already have it.
- The newest 300 per chat are kept, and deleting a chat deletes them. Only times and RAM are stored, no text.
- Rejected: keeping the times in the window (a first version in this branch), since they were gone after a restart.

Limit: replies from before this change have no time after a restart.

**Phone:** the same view and history, no new command.

## Changes
Branch `fix/T-215-keep-model-and-steers` (with T-215 and T-216), PR [#186](https://github.com/Oralino/Central-Hub/pull/186), merged as `69062f1`. Commits: `1fa0dc3`, `b9bef3a`. Files: `src-tauri/src/chats/times.rs` (new), `mod.rs`, `model.rs`, `runs.rs`, `hub.rs`, `src-tauri/src/ram/mod.rs`, `src/chats/replyGroups.ts`, `liveRuns.ts`, `api.ts`, `tests/chats/replyGroups.test.ts`.

## Verification
- Tests: `times.rs` (restart, limit, deleting, matching) and "a saved reply shows the time kept on the message it answered".
- Dev app, after a full restart of the app: Claude Code (17s, then a quick "ok" without a time) and Antigravity (17s, 27s, 14s, 6s) each kept their times. A plain chat on Ollama kept its 10s after a quick reply and a reload of the window.
- Not tested again after this change: Codex and the phone view (both use the same history and view).
- Checks: `cargo test` 1294 passed; 0 failed; `npm test` 279 passed; clippy, fmt, typecheck, lint, format check and build pass. Review and QA searches by Gemini Hydrogen (follow-up): no findings.
