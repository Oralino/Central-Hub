# T-120: "This chat" totals stay empty after a new chat's first reply

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-15 · **Closed:** 2026-12-15
- **GitHub Issue:** -

## Summary
In the right-hand panel, the "This chat" row kept saying "Totals show after the first reply." for a chat the hub just started, until the owner switched to another chat and back.

## Cause
`ChatTotalsRow` skipped loading stats whenever `chat.isNew` was true. That flag stays set on the chat for the rest of the session it was started in; only reopening it from the index clears it.

## Decision
A chat is "waiting for its first reply" only while `chat.isNew && tick === 0` (`tick` is the chat's finished-reply count), the same rule as `ChatView`'s `waitingForNew`. A first read that fails because the chat is not in the list yet is retried up to 6 times, 1 s apart, for a just-started chat only. Left as is (review): a first reply that fails or is cancelled keeps the waiting text, as in `ChatView`. Not reproduced: the panel's context card (`ChatContextCard`) appeared on its own in new Codex and Claude Code chats, so it is not changed.

## Changes
- `src/components/ChatTotalsSection.tsx`
- Branch `fix/T-119-codex-live-quota`; commit `42a3d19` fix: load a new chat's totals once its first reply ends (T-120). Shipped in one PR with T-119.

## Verification
- Dev app (`dev:debug`): before the fix a new Claude Code (Haiku) chat kept "Totals show after the first reply" after the reply; after the fix the row showed "47.2k tok · 1 turn · on plan" without switching chats. Re-run after adding the retry: same result.
- `code-reviewer`: no bugs; the failed-first-read race was fixed with the retry; the failed or cancelled first reply left as is. `qa-checker`: format, lint, typecheck, build pass (run before the retry; format, lint, typecheck re-run after).
- Not tested: a failed or cancelled first reply, Antigravity and Hub chats, a chat switched to another model, the retry path itself (the first read succeeded each time).
