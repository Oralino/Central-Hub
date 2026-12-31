# T-217: A reply's time moves to the next short reply

- **Type:** bug
- **Status:** open
- **Opened:** 2026-12-31 · **Closed:** -
- **GitHub Issue:** -

## Summary
A reply shows "Done in 28s, 2 steps". Send a short message that is answered in under 5 seconds: the first reply loses its time, and the short one shows "Done in 28s". Seen while testing T-215.

## Cause
Likely `clearItems` in `src/chats/liveRuns.ts`: it keeps the newest "worked" line because the history doesn't hold it. A quick reply without steps adds none, so the older line stays and lands under the newest reply.

## Decision
TBD

## Changes

## Verification
