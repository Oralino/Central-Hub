# T-138: A build job blocks when a worker doesn't commit its files

- **Type:** bug
- **Status:** open
- **Opened:** 2026-12-22 · **Closed:** -
- **GitHub Issue:** -

## Summary
In a two-task job on 2026-12-22 (Claude Code lead on Haiku, one Claude Code and one Codex worker) both workers wrote the right file and left it uncommitted. The lead saw an empty diff, the merge was refused with "review pending" although the lead had approved, and both tasks ended blocked. Found while testing [T-136](../in-progress/T-136-near-identical-rule-files.md), which doesn't touch this code.

## Cause
Not confirmed. A search of `src-tauri/src/orchestrator/` found nothing that commits a worker's files or tells the worker to. The refused merge after an approval may be a second cause (`REVIEW_PENDING` in `review.rs`).

Second job the same day: the task told a Claude Code worker to commit, and `git add a.txt` was refused with "This command requires approval". So asking in the prompt is not enough.

## Decision
To settle: the hub commits a finished worker's files itself, or the worker's prompt asks for it.

## Verification
To do: repeat the job above; both files merge.
