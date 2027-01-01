# T-216: A steered message leaves the chat when the reply ends

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-31 · **Closed:** 2026-12-31
- **GitHub Issue:** -

## Summary
A message sent with Steer shows while the reply runs and the agent acts on it. When the reply ends, the message is gone from the chat.

## Cause
When a reply ends, the view replaces its live copy with the saved history. Claude Code saves a message it read mid-reply only as a line of type `attachment` (`queued_command`), not as a `user` line, and `read_transcript_inner` read only `user` and `assistant` lines. In 80 recent sessions, all 41 steered messages were saved that way and none had a `user` line.

The same reader feeds the handoff and the chat search, so steered messages were missing there too.

## Decision
- The reader takes `queued_command` lines with `commandMode: prompt` as the owner's message, at the place where Claude read it. The CLI's own notices (`task-notification`) and lines with a non-human `origin` stay out.
- They are `uncounted` (T-207), so the positions saved for switched threads don't move.
- Rejected: keeping the live copy after the reply, since the message would still be gone after reopening the chat.

This also brings back the steered messages of older chats. Codex saves a steer as a normal user message.

**Phone:** the same reader and view, nothing to add.

## Changes
Branch `fix/T-215-keep-model-and-steers` (with T-215 and T-217), PR [#186](https://github.com/Oralino/Central-Hub/pull/186), merged as `69062f1`. Commit: `dc8a885`. Files: `src-tauri/src/chats/claude.rs`, `tests.rs`.

## Verification
- Dev app (same run as T-215): a message steered in during the first of three commands was followed, stayed in its place after the reply ended, after the next message, and after a reload.
- `a_message_steered_into_a_reply_stays_in_the_history` covers text and block prompts, the CLI's own notices, other origins, and the unchanged count.
- Checks and review: see T-215.

- Codex, Antigravity and the phone view (see T-215): a message steered in between two commands was followed and stayed in its place after the reply.
