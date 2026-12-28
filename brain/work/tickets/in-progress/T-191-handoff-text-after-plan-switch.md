# T-191: The handoff text shows in the chat after a switch in Plan mode

- **Type:** bug
- **Status:** in progress
- **Opened:** 2026-12-27, **Closed:** -
- **GitHub Issue:** -

## Summary
Switching a chat to Antigravity in Plan mode shows the hidden context in the owner's message: `/plan <!-- hub-handoff --> User: ... <!-- /hub-handoff -->`. Seen on the desktop and the phone while testing PR #168, with Claude Haiku to Gemini Neon.

## Cause
Probably: `handoff.rs` strips the block only at the very start of a message, and in Plan mode `/plan ` comes before it. Not confirmed.
