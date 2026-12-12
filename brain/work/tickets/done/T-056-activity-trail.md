# T-056: Current step while working, Worked-for line after

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-12 · **Closed:** 2026-12-12
- **GitHub Issue:** -
- **PR:** #36

## Summary
The working indicator (T-055) only said "Working…". Show what the agent is doing now, and leave a short summary when the reply ends.

## Decision
The indicator reads the tool steps `liveRuns` already keeps (all providers send them), so Claude, Codex, Qwen and Gemini look the same; no new provider events. Tool names map to kinds (edit, read, command, search, web, task, other). The indicator moves from above the composer into the chat stream, after the live lines. When a reply ends after tool steps or 5+ seconds, a `worked` live item ("Worked for 45s · Ran 2 commands") is added; `clearItems` keeps the newest one because history does not hold it.

## Changes
- `src/components/ActivityTrail.tsx` (new): `WorkingIndicator`, `WorkedLine`, `currentActivity`, `summarizeSteps`.
- `src/chats/liveRuns.ts`: `worked` item on `done`; `clearItems` keeps it.
- `src/components/ChatView.tsx`: uses the new components; old local indicator removed.
- Branch: `feat/T-056-activity-trail`.

## Verification
- `npm run typecheck`, eslint and prettier on the changed files: pass.
- Watched in the dev app: the indicator and the Worked line show for a Claude Code reply.
