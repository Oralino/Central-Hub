# T-181: Job logs glued words together

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-26 · **Closed:** 2026-12-26
- **GitHub Issue:** -

## Summary
"The retry queue needs" showed as "The retry queueneeds" in a job's live log.

## Cause
`useJobFeed` trimmed the end of the open line after every streamed piece, so a space at the end of a piece was lost.

## Decision
The space is kept while a line is still open and trimmed when it closes.

## Changes
Branch `fix/T-176-keep-unmerged-work`. `src/jobs/useJobFeed.ts`, the joining rule in its own file with tests. PR #164 (merged). Commits: 007092b "fix: keep spaces between streamed pieces in job logs (T-181)".

## Verification
- New tests for the joining rule.
- Dev app over the debug port: streamed pieces sent as job events to a scratch job read "The retry queue needs a cap on attempts." in its Activity tab.
- All checks pass (1,136 Rust and 198 frontend tests). Review by Codex (GPT-6-Luna): one finding dropped (line breaks inside a piece are handled as before).
