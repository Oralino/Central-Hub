# T-138: A build job blocks when a worker doesn't commit its files

- **Type:** bug
- **Status:** in progress
- **Opened:** 2026-12-22 · **Closed:** -
- **GitHub Issue:** -

## Summary
In a two-task job on 2026-12-22 (Claude Code lead on Haiku, one Claude Code and one Codex worker) both workers wrote the right file and left it uncommitted. The lead saw an empty diff, the merge was refused with "review pending" although the lead had approved, and both tasks ended blocked. Found while testing [T-136](../done/T-136-near-identical-rule-files.md), which doesn't touch this code.

## Cause
Not confirmed. Read in the code on 2026-12-22, after the tests:
- Central does commit a worker's files itself (`Workspace::commit_task_changes`), but only inside `merge_task`. Until then the lead sees uncommitted files and, with `git diff <branch>...HEAD`, an empty diff.
- `merge_task` is refused first by `review_gate` (`orchestrator/review.rs`): "no reviewer has looked at the work yet". The lead's own `review_result` approval doesn't seem to count as a review round; the owner is meant to run or skip the review (T-098).

So the job may only have been waiting for the owner, while the lead blamed the uncommitted files and marked both tasks stuck, which would hide the Review and Skip choice (`gate_block` returns nothing while a task is blocked).

Second job the same day: the task told a Claude Code worker to commit, and `git add a.txt` was refused with "This command requires approval". So asking in the prompt is not enough.

## Decision
To settle after the cause is confirmed. Options:
- commit a finished worker's files as soon as it is done, so every diff is right;
- have the refusal tell the lead that it is waiting for the owner, and to stop instead of marking the task stuck;
- decide whether the lead's `review_result` should count as the review.

## Verification
To do: repeat the job above; both files merge.
