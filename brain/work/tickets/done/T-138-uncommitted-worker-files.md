# T-138: A build job blocks when a worker doesn't commit its files

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-22 · **Closed:** 2026-12-28
- **GitHub Issue:** -

## Summary
In a two-task job on 2026-12-22 (Claude Code lead on Haiku, one Claude Code and one Codex worker) both workers wrote the right file and left it uncommitted. The lead saw an empty diff, the merge was refused with "review pending" although the lead had approved, and both tasks ended blocked. Found while testing [T-136](T-136-near-identical-rule-files.md), which doesn't touch this code.

## Cause
`git` shows a new file in no diff until it is added, and Central committed a worker's files only at the merge. So the lead saw an empty diff. The merge was refused because the owner had not run or skipped the review, but the refusal did not say that only the owner can. The lead then reported the tasks as stuck, which hid Run review and Skip.

## Decision
Central commits a finished worker's files on the task's own branch before the task turns to review. A refused merge now says that only the owner can go on and that the lead must stop. A stuck report for a task that waits for review or QA is refused with the same words. Rejected: counting the lead's own `review_result` as the review, because the owner decided in T-098 that the owner runs or skips it.

## Changes
Branch `fix/T-137-open-tickets`, PR #177 (`b8fbd0a`).
- `src-tauri/src/orchestrator/engine.rs` (`commit_finished_work`, `merge_task`, `report_blocked`).
- Tests in `orchestrator/tests.rs` and `review_tests.rs`.

## Verification
- Automated tests: `cargo test` (1216 passed, including `orchestrator::tests` and `orchestrator::review_tests` covering `commit_finished_work`, owner-only merge refusal, and `report_blocked` refusal on review/QA-pending tasks), `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.
- Dev app (`npm run dev:debug` + `cdp.mjs`): ran two live build jobs (`t138-scratch` with `gemini-4-neon` worker writing `codeword.txt`, and `t138-verify-scratch` with `gemini-4-carbon` lead & worker writing `hello.txt` without running `git commit`). In both jobs Central automatically committed the new file (`task(task-1): save worktree changes`) onto the task branch before moving to `reviewPending`, the lead stopped cleanly instead of marking the task stuck, and finishing merged `hello.txt` into `hub/job-1798453297-1`.
- Independent review (`codex-qa-2` on Gemini Hydrogen): no findings; QA searches clean.
