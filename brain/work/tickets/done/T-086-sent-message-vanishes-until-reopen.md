# T-086: A sent message vanishes until the chat is reopened

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-12 · **Closed:** 2026-12-12
- **GitHub Issue:** -
- **PR:** combined with T-085

## Summary
In a Claude Code chat, a message was sent and the agent answered, but the message did not show until the owner switched to another chat and back.

## Cause
Reasoned from the code; not reproduced. A finished run that still listed background tasks stays mapped to its chat. The CLI's own next turn can end later with a `done` event for that old run. `apply` then set the chat's `run` to null, though the new message's run was in flight. The history reload that follows saw an assistant message last and called `clearItems`, which dropped the live items, including the new user message. The reply still streamed in.

## Decision
`sendMessage` calls `detachOldRuns` first: it removes every earlier run id mapped to the chat (and its finished marker), so their late events no longer touch the new run's state. Rejected: comparing run ids inside `apply` (the new run's id is empty until the backend answers, so the old and new run can't be told apart then). `switchChat` is not changed.

## Changes
- `src/chats/liveRuns.ts`: `detachOldRuns`, called in `sendMessage`.
- Branch: `fix/T-085-T-086-chat-display`.

## Verification
- `npm run typecheck`, Prettier and ESLint on the file: pass.
- Not reproduced or tested in the app; the cause is reasoned from the code.
