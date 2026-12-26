# T-170: Switching chats jumps up, shows a pile of task rows and loads blank

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-25 · **Closed:** 2026-12-25
- **GitHub Issue:** -
- **Branch:** `fix/T-170-chat-switch`

## Summary
After switching chats the view could end up partway up; a running chat showed a long stack of "Tasks done" rows while loading; every switch started blank for 1 to 3 seconds on long chats.

## Cause
- The view scrolled to the end only when messages changed, not when pictures, cards or late history grew the chat afterwards.
- Until the history arrived, all earlier task lists were placed on the one reply on screen.
- No history was kept between visits.

## Decision
Watch the chat column's size and stay at the end while following (not right after a fold is clicked). Hide earlier task lists while loading. Keep the last 8 histories in memory and refresh them on open.

## Changes
`src/components/ChatView.tsx`, `src/chats/transcriptCache.ts`, `tests/chats/transcriptCache.test.ts`.

## Verification
Dev app, real chats: with 800px added after opening, the view stayed 23px from the end (839px without the fix). Scrolled 1000px up, growth did not move it. A long chat opened before showed its text 60ms after the click (blank without the fix).

Not tested: a running chat while its history loads (the task row pile).

Checks: typecheck, lint, format and 189 tests pass. Review by one subagent: three findings fixed and checked again. Retested in the dev app after the fixes: growth stays at the end, also after a fold is opened.
