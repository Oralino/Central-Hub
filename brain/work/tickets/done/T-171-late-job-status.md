# T-171: A late job status report could bring back an old prompt

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-25 · **Closed:** 2026-12-26
- **GitHub Issue:** -

## Summary
`orchestrator::review_tests::running_the_review_clears_the_prompt_and_an_approval_asks_for_qa_without_starting_it` failed now and then under load: 2 blocked status changes instead of 3 (`[Running, Blocked, Running, Blocked, Running]`). Found while testing [T-170](T-170-open-project-html.md); unchanged `main` failed the same way 2 times in 60 with 10 copies at once.

## Cause
`JobHandle::emit` sent `JobUpdated` events and called the status hook after the job lock was released, with the state copied before. A worker thread's "Blocked" could therefore land after the "Running" of the owner's next step. The app had the same problem as the test: the Jobs screen applies the event as it comes, so it could show a prompt already dealt with until the next event, and a Windows notification could be sent for it.

## Decision
- `emit` hands every `JobUpdated` to `report_job`: under a new `report_lock` it reads the job as it is now and tells the UI and the hook. A report is never older than the one before it. Two quick changes may arrive as one, which is right for a prompt that is already gone.
- The test took owner steps before the previous prompt was reported. It now waits for each report (`prompted`), instead of a fixed 150 ms sleep.
- Rejected: only fixing the test (the app would keep the bug); a queue filled under the job lock (keeps every step, but every caller that builds an event would change, and it would still announce outdated prompts).
- Not covered: `TaskUpdated`, `AgentUpdated` and `ReviewUpdated` events still carry the state copied before.

## Changes
Branch `feat/T-170-open-project-html`. `orchestrator/engine.rs` (`emit`, `report_job`), `orchestrator/review_tests.rs` (new `a_late_job_event_never_reports_an_older_state`).

PR https://github.com/Oralino/Central-Hub/pull/160. Commits:
- `1c2c061` docs: record the notification and canvas tests (T-171, T-172)
- `d53ff66` fix: a late job status report no longer brings back an old prompt (T-171)

## Verification
- **Tests:** the failing test passed 150 of 150 runs with 10 copies at once; it and three related ones passed 72 of 72 runs with 12 at once. The new test sends an outdated event on purpose.
- **Dev app, 2026-12-26:** two mock-provider jobs in a scratch repo. After the first prompt, Skip review, Skip QA and Cancel, the last event the UI got matched the job's real state.
- **Windows notifications, dev app,** read from Windows' own notification history: a job gave one for the review prompt and one for the QA prompt, none for skipping QA or cancelling. Skipping both the moment the prompt appeared, 5 jobs in a row, gave each job its review, QA and finished notifications once, in order, none late. None while Central was in front; with a browser page open that failed, which is [T-173](T-173-window-lookup-with-browser.md).
- **Not tested in the app:** a running review (mock jobs can't start one: the reviewer needs another provider than the writer; the Rust tests cover it).
- **Checks:** Prettier, ESLint, typecheck, build, clippy with warnings as errors and `cargo fmt --check` pass; `cargo test` passed twice in a row (1129 tests). Reviewed by GPT-6-Luna (Codex): no findings.
