# T-162: A job that only waits for Finish isn't in Needs you

- **Type:** bug
- **Status:** in progress
- **Opened:** 2026-12-24, **Closed:** -
- **GitHub Issue:** -

## Summary
Found with a real job in T-161. After QA passes, the job waits for the owner to press Finish job, but it counts as running: no entry in Needs you, no amber count beside Jobs, no notification. The Jobs tab itself says it since T-161.

## Cause
`gate_block` (`src-tauri/src/orchestrator/review.rs`) returns nothing once review and QA are settled, so the job is set back to running although no agent works on it.

## Decision
Open. A block of its own (for example `readyToFinish`), shown in Needs you like the review and QA prompts; the Jobs tab's own check (`readyToFinish` in `src/review/display.ts`) can go then.

## Changes
-

## Verification
-
