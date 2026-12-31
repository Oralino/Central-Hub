# T-217: A reply's time moves to the next short reply

- **Type:** bug
- **Status:** in progress
- **Opened:** 2026-12-31 · **Closed:** -
- **GitHub Issue:** -

## Summary
A reply shows "Done in 28s, 2 steps". Send a short message that is answered in under 5 seconds: the first reply loses its time, and the short one shows "Done in 28s". Seen while testing T-215.

## Cause
`clearItems` in `src/chats/liveRuns.ts` keeps only the newest "worked" line, because the history doesn't hold it, and `groupReplies` puts it under the last reply. A reply under 5 seconds without steps adds none, so the older line stayed and landed under it. Every other new reply also took the time away from the one before.

## Decision
- Every reply's time is kept (the newest 100), and `placeWorked` puts each under its own reply: the last one whose message was sent before that time ended.
- A quick reply gets a time too, marked `quick` and not shown under it.
- Antigravity's history has no send times, so only the newest time can be placed there after a reload of the history.
- As before, times are gone after a restart of the app.

**Phone:** the same view, nothing to add.

## Changes
Branch `fix/T-215-keep-model-and-steers` (with T-215 and T-216): `src/chats/liveRuns.ts`, `src/chats/replyGroups.ts`, `tests/chats/replyGroups.test.ts`.

## Verification
- New test: "each kept time goes under the reply it timed, and a quick reply shows none".
- Dev app: Codex 32s and 20s, Antigravity 45s and 6s, each under its own reply. Phone view: 30s stayed with the first reply and a quick "ok" showed no time.
- Checks and review: see T-215.
