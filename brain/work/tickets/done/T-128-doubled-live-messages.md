# T-128: A message shows twice in Codex and Antigravity chats

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-19 · **Closed:** 2026-12-19
- **GitHub Issue:** -

Owns this bug. Neighbours: [T-110](T-110-send-while-working.md) (live items while a reply runs), [T-056](../done/T-056-activity-trail.md) (the kept "Worked for" line).

## Summary
In Codex and Antigravity chats a sent message, and the start of its reply, sometimes showed twice in the open chat: after a stopped Codex reply, and on the second or third message of an Antigravity chat (also with a "Worked for" line from the previous reply in between). Reopening the chat showed it once; the session files hold it once. Found while checking PRs 122 and 123; seen on `main` too, so not from those PRs.

## Cause
When a reply ends, `ChatView` reloads the chat's history. It clears the live items only when the history ends with the reply. When it keeps them (a stopped or failed reply, or a history without the reply yet, as Antigravity writes its file late), it still showed the whole history, which already held the prompt, so the turn was drawn from both. The old trim (`trimInFlightTranscript`) only ran while the reply was still running, and only matched a history ending in the prompt or in the prompt plus one answer.

## Decision
`trimShownByLive` (`src/chats/liveTranscript.ts`) runs whenever the live items stay: it cuts the history at the user message that matches the first live prompt, but only when every user message after it is one of the following live prompts, in order, so an earlier identical prompt is never cut. It replaces the mid-run trim. Rejected: clearing the live items whenever a run ends (loses the stop and error notes, and blanks a reply Antigravity hasn't written yet); de-duplicating while drawing in `groupReplies` (would need to match pieces, not just prompts).

## Changes
- Merged in PR #124 (2026-12-19).
- `src/chats/liveTranscript.ts` (new), `src/components/ChatView.tsx` (transcript effect; old helper removed), `tests/chats/liveTranscript.test.ts` (new).
- Branch `fix/T-128-doubled-live-messages`.

## Verification
- Before, dev app on `main` (2026-12-19): an Antigravity chat (Gemini Neon) showed its third message twice, with the second reply's "Worked for 5s" line between the copies; on the PR 123 branch the same happened on the second message, and a Codex chat (GPT-6-Luna) showed its prompt and first line twice after Stop. Reopening showed each once.
- Unit tests (`tests/chats/liveTranscript.test.ts`, 9): the Antigravity refused-tool case, a stopped reply, live items kept from an earlier turn, a prompt not yet in the file, an earlier identical prompt, a repeated prompt whose new copy isn't in the file, an unread steer, only the kept "Worked for" line, and the two in-flight cases of the old trim. `npm test` 84 passed, typecheck, lint, Prettier.
- Dev app on this branch, test folder `cx-t122-probe`: Antigravity, three messages (ok, two, the refused ping): each shown once, replies and the refusal in place. Codex, a reply then Stop during `ping -n 40`: each message once, the stop note kept, no `ping` left; after a reload the history shows the same. Claude Code (Haiku), a reply then Stop during a story: each message once, the stop note kept.
- `code-reviewer`: two should-fix points fixed (a repeated prompt such as "continue" could cut the previous turn; an unread steer could anchor the cut), both now with tests. Not changed: a Claude prompt with attached files may not match the live text, so it is not trimmed (as before).
- `qa-checker`: all checks passed (typecheck, lint, Prettier, `npm test` 84, build, `cargo fmt`, clippy, scans).
- Not tested: light theme and narrow windows (no layout change).
