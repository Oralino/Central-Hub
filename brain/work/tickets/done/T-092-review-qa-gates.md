# T-092: Reviewer and QA gates

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-13 · **Closed:** 2026-12-14
- **GitHub Issue:** -

## Summary
A job can now be read by a reviewer agent and checked by a QA run before its pull request is created.
The flow is: worker, reviewer (read-only, verdict plus line comments), worker fixes on the job branch, QA (the repo's own checks in the local job worktree, no edits), Create PR.
Phase 3 of 5 of the roadmap prototype (T-090 to T-094, stacked local branches).

## Decision
- **Data model:** `Job.review` (`ReviewState` in `orchestrator/review.rs`) holds config, rounds, comments, QA runs, an override record and the writer's provider and model. It is persisted with the job and loads from old snapshots (serde defaults, tested).
- **One thread:** agent and owner comments live in one list, each with an author (Agent with provider and model, or You), severity (Must, Suggestion) and status (Open, Fixing, Fixed, Dismissed).
- **Gate in Rust:** `review_gate` is checked in `merge_task`, `GitHub::create_pr` and `GitHub::merge`, not only in the UI. The refusal names the missing step.
- **Different reviewer:** a reviewer must run on another provider, or on the same provider with another model. Otherwise a review does not start and the UI shows a warning (`review_blocker`).
- **Read-only is enforced:** the worktree status and HEAD are compared before and after a review and after QA. A change discards the result and is undone with git.
- **3 rounds:** round 3 still asking for changes sets Blocked (T-090) with the reason while the job is live. The existing Blocked notification fires.
- **Accepted decisions:** a QA-fix does not use a review round; an owner comment on an approval re-opens it and counts as a round; CI is polled (T-091); QA runs in the local job worktree.
- **Job stays live:** a finished job cannot be resumed or Blocked, so `finish_job` and the default auto-run driver defer while the gate is open. The job ends through `complete_after_review` (the "Finish job" button) once review and QA pass or the owner overrides.
- **Roles:** the roster agent gets `roleKind` (Writer, Reviewer, QA). Legacy free-text roles that contain "review" or "qa" map to Reviewer or QA. Reviewer and QA agents never take ordinary tasks.
- **Overlaps:** T-090 (Blocked, notifications), T-091 (PR, CI, `deliver_to_worker`), T-065 (diff comments reused).
- **Out of scope:** privacy gate before push (known gap), security hardening, a real agent or real gh in tests.

## Changes
Branch `feat/T-092-review-qa-gates` (local, from `feat/T-091-pr-ci-loop`).
Backend: `orchestrator/review.rs`, `review_tests.rs`, `merge_task`, `finish_job`, `select_worker`, `github/` gate, 9 Tauri commands, `RoleKind` in the store.
Frontend: `src/review/` (strip, verdict card, comment thread, check rows, panels), `DiffArtifact` comment authors, `AgentModal` role kind.
Screenshots: `brain/work/tickets/shots/T-092/`.

## Verification
- Local CI: format check, lint, typecheck, build, `cargo fmt --check`, clippy `-D warnings`, `cargo test` all pass (see the report for numbers).
- Rendered in the browser dev mock: changes requested, QA failed, approved with QA passed, ready for PR, PR open with failed CI, blocked after 3 rounds, review and QA off.
- Not checked: a real reviewer agent run, a real QA run of the full repo checks, real gh, a real toast. QA running (state 2) is not in the screenshots because the mock finishes the run.

## Follow-up fix: review timeout and Stop review
- **Review timeout:** new review setting `timeoutMinutes` (`ReviewConfig.timeout_minutes`), default 20, 0 = no limit; old saved jobs load with the default. A watchdog thread (waits on a channel, no polling) cancels only the reviewer's own child token when it elapses. The round ends with `error` "Reviewer did not answer", records no round, and the job goes Blocked (`BlockKind::Other`, reason "Reviewer did not answer within N min ..."). Shown read-only as "Review timeout: 20 min" or "no limit" on the verdict card (no editor exists for the other review settings either).
- **Stop review:** new owner-only command `stop_review(job_id)` (not a hub tool). It errors "No review is running." when none runs; otherwise it cancels the reviewer. The round ends with no verdict, `error` "Review stopped.", the job is not blocked or cancelled, the round does not count toward max rounds, and the merge gate stays closed. The Review tab shows a "Stop review" button while a review runs.
- **Tests:** `review_tests.rs` (timeout blocks, stop then re-review, stop with nothing running, 0 = no limit, old config JSON) using a `BlockingReviewer` fake; the limit is injectable via `set_review_timeout_override` in tests.
