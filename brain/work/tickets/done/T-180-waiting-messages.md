# T-180: Waiting messages could get lost or stuck

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-26 · **Closed:** 2026-12-26
- **GitHub Issue:** -

## Summary
Sending a message in one chat dropped the one waiting for a Strata model in another chat. A queued follow-up could also stay stuck until something else was sent.

## Cause
`queuedSend.ts` held one waiting message for the whole app. `drainNext` in ChatView marked a follow-up as going out and never took that back when the send did not happen.

## Decision
One waiting message per chat, each with its own watcher. A follow-up that did not go out is freed: it goes when the owner comes back to the chat, or shows as held when the send failed in the open chat.

## Changes
Branch `fix/T-176-keep-unmerged-work`. `src/chats/queuedSend.ts`, `src/components/ChatView.tsx`, tests. PR #164 (merged). Commits: 4c740f1 "fix: keep one waiting message per chat and never lose a queued one (T-180)".

## Verification
- New tests for the per-chat store: two chats and the new chat each keep their message, one send, replace, fail, retry, take, a watcher that sends at once.
- Dev app over the debug port: a message waiting in another chat stayed while one waited in a new chat; cancelling the second showed "Not sent" and left the first.
- Two more losses fixed on the way: a follow-up that could not join running background workers is put back in the queue, and a message sent later no longer clears the files attached in the chat that is open then.
- All checks pass (1,136 Rust and 198 frontend tests). Review by Codex (GPT-6-Luna): one finding fixed (a watcher that ends at once is stopped).
- Not tested in the app: a real Strata load, and the held follow-up after a failed unload.
