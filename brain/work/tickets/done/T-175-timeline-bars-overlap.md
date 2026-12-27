# T-175: Bars in a job's Activity timeline cover each other

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-26, **Closed:** 2026-12-26
- **GitHub Issue:** -

## Summary
In Jobs, Activity, "When each agent worked", the bars of one agent lay on top of each other and their titles ran together (seen by the owner on the T-116 job).

## Cause
A bar ran from the task's `createdAt` to its `updatedAt`. The core moves `updatedAt` again on review, merge and Finish, so a task that took minutes got a bar up to the end of the job, over the agent's later tasks. The time on a task card had the same fault. An agent only takes a task when its last one has ended, so real runs can't overlap.

## Decision
- The core notes when a run ends, `Task.endedAt`, once. Bars, their tooltips and the time on a card use it.
- Jobs saved before this have no such time. There a run ends at the latest when the same agent got its next task. An agent's last task can still look too long in those jobs; the real end was never saved.
- Very short tasks get a minimum width. They now move the next bar along instead of lying under it, and 2px separate tasks that follow each other.
- Rejected: stacking overlapping bars in extra lanes. It would show work at the same time that never happened.

## Changes
Branch `fix/T-175-timeline-overlap`, PR [#163](https://github.com/Oralino/Central-Hub/pull/163). Commit: `03c3c34` fix: bars in a job's Activity timeline no longer cover each other.
- `src-tauri/src/orchestrator/`: `Task.ended_at` and `end_run` (`model.rs`), called in `engine.rs` and `history.rs`, with tests.
- `src/jobs/timelineBars.ts` (new, with `tests/jobs/timelineBars.test.ts`), used by `JobTimeline` and `TaskBoard`; `JobsView` gives the board all tasks.
- `brain/design/COMPONENTS.md`: what a segment spans.

## Verification
- **Dev app, the owner's T-116 job** (saved before this change): 6 overlaps before, none now, and each card shows the same time as its bar. Screenshot: [after.png](../shots/T-175/after.png).
- **Dev app, a made-up live job** (job events sent to the window only, nothing saved): done, failed, review, blocked and running tasks with `endedAt`, two of them one second long. No overlap, in dark and light. Picking the agent still filters the output.
- **Found that way and fixed:** the board got the tasks without the replaced tries, so a card said 14m where its bar said 12m; and a bar's padding kept it at 14px or wider, so one-second tries still covered each other by a few pixels.
- **Checks:** Prettier, ESLint, typecheck, build, 193 frontend tests, `cargo fmt --check`, clippy and 1130 Rust tests pass.
- **Review** (codex-qa): no findings.
- **Not tested:** a new real job with agents (the end of a run is covered by the Rust tests), and a narrow window.
