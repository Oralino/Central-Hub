# T-162: A job that only waits for Finish isn't in Needs you

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-24, **Closed:** 2026-12-28
- **GitHub Issue:** -

## Summary
Found with a real job in T-161. After QA passes, the job waits for the owner to press Finish job, but it counts as running: no entry in Needs you, no amber count beside Jobs, no notification. The Jobs tab itself says it since T-161.

## Cause
`gate_block` (`src-tauri/src/orchestrator/review.rs`) returns nothing once review and QA are settled, so the job is set back to running although no agent works on it.

## Decision
A new block kind `readyToFinish`. The core sets it when review and QA are settled, a task waits to be merged, nothing runs and the lead has ended. A lead that still works merges and finishes by itself. It shows in Needs you, counts beside Jobs and sends the notification "Job is ready to finish". It never stops Finish. The checks Home and the Jobs tab made by themselves are gone.

## Changes
Branch `fix/T-137-open-tickets`, PR #177 (`b8fbd0a`, `32fe489`).
- `src-tauri/src/orchestrator/` (`model.rs`, `review.rs` `finish_block`, `blocked.rs` `sync_gate`, `engine.rs` `set_lead_live`).
- `src-tauri/src/notify/mod.rs`.
- `src/jobs/` (`api.ts`, `display.ts`, `BlockedActions.tsx`).
- `src/review/display.ts`.
- `src/home/` (`home.ts`, `HomeOverview.tsx`).
- Tests.

## Verification
- Automated tests: `cargo test` (1216 passed, including `orchestrator::blocked::tests`, `orchestrator::review_tests`, `notify` tests), `npm test` (240 passed, including `tests/home/home.test.ts`), `cargo clippy --all-targets -- -D warnings`, `npm run lint`, `npm run typecheck`, `npm run build`.
- Dev app (`npm run dev:debug` + `cdp.mjs`): on live scratch job `1798453297-1` (`t138-verify-scratch`), skipped review (`qaPending` appeared in `needs_you_list`), then skipped QA after the lead ended — job transitioned to `status: "blocked"`, `blocked.kind: "readyToFinish"`, appeared in `needs_you_list` (`job:1798453297-1`), counted in the sidebar Needs you and Jobs badges, showed `"A job is ready to finish"` on Home and in Needs you (verified visually via screenshots), and `complete_job_after_review` merged the work and cleared Needs you. Also checked Home and Jobs in light theme and at narrow width (680x800). Not tested: Windows desktop toast display (covered by `notify` unit tests).
- Independent review (`codex-qa-2` on Gemini Hydrogen): no findings; QA searches clean.
