# T-057: A new chat's messages vanish until reopened

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-12 · **Closed:** 2026-12-12
- **GitHub Issue:** -
- **PR:** #37

## Summary
After the first reply of a new chat, its messages could disappear until the chat was reopened from the sidebar.

## Decision
**Cause:** when a reply ends, `ChatView` reloads the history and then clears the live messages. For Claude Code and Hub chats it cleared them without checking the history; a brand-new chat's history may not hold the reply yet, so nothing was left to show. **Fix:** clear only when the loaded history ends with the assistant's reply, for every provider. Rejected: delaying the reload (a guess at timing).

## Changes
- `src/components/ChatView.tsx`: the clear condition in the transcript effect.
- Branch: `fix/T-057-new-chat-vanish`.

## Verification
- `npm run typecheck` and prettier: pass.
- Owner started new chats in the dev app after the fix and nothing vanished. I could not reproduce the bug myself before the fix, so the cause is reasoned from the code rather than caught.
