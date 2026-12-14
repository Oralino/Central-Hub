# T-095: Long lines spill out of the sent message box

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-13 · **Closed:** 2026-12-13
- **GitHub Issue:** -

## Summary
Pasting text with long unbroken strings (file paths, URLs) into a chat drew them past the right edge of the message box.

## Cause
The user bubble and the "Not sent" bubble kept white space (`whitespace-pre-wrap`) but never broke inside a word.

## Decision
`break-words` on both bubbles, as agent replies already have. `break-all` was rejected: it also splits ordinary words.

## Changes
`src/components/ChatView.tsx`, branch `fix/T-095-wrap-long-message-lines`, PR https://github.com/Oralino/Central-Hub/pull/85.

## Verification
The same CSS on a standalone test page: a long path overflowed before and wrapped inside the box after. Not checked in the running app.
