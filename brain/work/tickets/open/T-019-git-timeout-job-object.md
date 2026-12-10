# T-019: Git timeout kills only git, and an interrupted merge is not aborted

- **Type:** bug
- **Status:** open
- **Opened:** 2026-12-10 · **Closed:** -
- **GitHub Issue:** -

## Summary
`workspace/git.rs` `run_git_with_timeout` kills only the git process on timeout, not its children (no Job Object), and a `try_wait` error leaves the child running. A merge stopped by the timeout leaves `MERGE_HEAD`, so the next merge in `workspace/mod.rs` `merge_task` fails as dirty.

## Cause
Found in the review of the T-012 fixes; not yet worked on.

## Decision
Planned: run git through `providers/process.rs` `spawn_in_job` and run `git merge --abort` on any merge error. Always-hard area (git on the owner's repos): code-reviewer and qa-checker.

## Changes
-

## Verification
-
