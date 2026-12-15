# T-099: A blocked task no longer lets the job finish

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-14 · **Closed:** 2026-12-14
- **GitHub Issue:** -

## Summary
A job with a Blocked task could be finished as Completed, or ended while a worker was still running.
Permission refusals in "File edits" mode were never named, so the block read as a generic "stuck", with no prompt and no pointer to the setting.
Now a blocked job stays live until the owner acts, a refusal is named, and the owner can retry or dismiss the block.

## Cause
`finish_job` only checked the review and QA gate, so a Blocked task did not stop it.
The worker collector did not count Refused events, so a permission block had no kind of its own.
When the orchestrator ended its turn with workers still running, finishing the job killed them.
A cancelled task was recorded as Failed.

## Decision
- A job is never finished (Completed or Failed) while a task or the job itself is Blocked.
  `finish_job` returns an error that tells the orchestrator to stop and leave it to the owner.
  The driver leaves the job Blocked and live, and `complete_after_review` refuses a blocked job.
  Owner Cancel still ends the job.
- A job whose orchestrator ended while workers run stays live: each running task is blocked for the owner, who keeps waiting or cancels.
- New `BlockKind::Permission`: a run that ends with refusals while the saved mode is neither Ask nor Full access blocks the task, and the reason names the mode and "Settings > Build-job workers".
  No block in Ask (the owner decides there), in Full access, or when the mode is unknown.
- Owner-only commands `retry_blocked_task` and `dismiss_blocked_task`.
  Retry creates a fresh task with the old title and assignee; the old one becomes Failed "Retried as ...".
  "Allow and retry" is valid only for a Permission block and sets a one-shot full-access flag for that run; it never writes the saved setting.
  No hub or MCP tool can unblock.
- A cancelled task is recorded as Cancelled, not Failed.
- Rejected: auto-retrying with full access (the owner must choose it), a new job status (Blocked already covers it).

## Changes
Branch `feat/T-097-blocked-task-resume`, on top of T-094.
- `fix: block, resume and name permission refusals for stalled tasks (T-099)`: backend (`blocked.rs`, `engine.rs`, `launchers.rs`, `notify/`), shared `src/jobs/BlockedActions.tsx` used in Needs you and the task board, dev mock job `job-048`, ARCHITECTURE.md note.
- `fix: never end a job over a running worker; record cancelled tasks as Cancelled (T-099)`.
- `NeedsYouItem.blockKind` added so the UI offers the right actions.

Merged in PR #90.

## Verification
- New tests cover the job reproduction (permission block, job Blocked, finish refused both ways, Cancel), the driver, `complete_after_review`, saved blocked jobs, retry, allow-and-retry, dismiss, Ask / Full access / unknown modes, the reason text and the launcher one-shot flag.
- `cargo fmt --check`, `cargo clippy -D warnings`, `cargo test`, and the frontend format, lint, typecheck and build checks pass.
- Checked by eye in the dev mock (synthetic data): Needs you row, task board card, "Allow and retry" dialog.
- Screenshots: `shots/T-099/needs-you-blocked.png`, `blocked-task-card.png`, `allow-and-retry-dialog.png`.
