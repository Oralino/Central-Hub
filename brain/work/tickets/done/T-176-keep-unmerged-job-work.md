# T-176: Ending a build job deleted work that was never merged

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-26 · **Closed:** 2026-12-26
- **GitHub Issue:** -

## Summary
A build job could end as Completed, with no error, while a finished task was never merged, and the task's branch was then deleted. Cancelling a job, stopping one agent and hitting a cost or token limit deleted unmerged branches and uncommitted files too. The cancel dialog said finished tasks stay on the job's branch, which was not true for tasks in Review.

## Cause
`JobWorkspace::cleanup` and `remove_task_worktree` removed worktrees with `--force` and ran `git branch -D` on every task branch without looking at whether the job branch had its commits. `finish_job` only checked the review gate and failed or cancelled tasks, so a task left in Review did not stop Completed (review off, or the gate already passed).

## Decision
- A task's worktree is removed without losing work: leftovers are committed to its branch (hooks and signing skipped, so they can't block it), and the branch is deleted only when the job branch has everything on it. If saving fails, the folder stays.
- `finish_job` refuses Completed while a task in Review has unmerged work, and tells the orchestrator to merge or reject it. Tasks that changed nothing (QA, reviews) don't count.
- An orchestrator that ends without merging: with review or QA on, the job stays live, since the owner's Finish merges it; else the job fails and names the tasks.
- The task's text says which branch or folder holds the work.
- Rejected: merging automatically when a job ends (nobody accepted that work), and keeping every worktree folder (disk use; a branch is enough).

## Changes
Branch `fix/T-176-keep-unmerged-work`. `workspace/mod.rs` (`retire`, `save_leftovers`, `has_unmerged_work`), `orchestrator/engine.rs`, `blocked.rs`, `driver.rs`, `tools.rs`, the texts of three confirm dialogs in `src/jobs/`, `ARCHITECTURE.md`. PR #164 (merged). Commits: 47898af "fix: keep a build job's unmerged work when it ends (T-176)".

## Verification
- Reproduced first in a throwaway clone: with review off, with review and QA passed, and on cancel, the task's branch and its commit were gone.
- New tests: cleanup keeps committed and uncommitted work (also with a commit hook that refuses) and deletes merged or empty branches; a worktree that can't be saved keeps its folder; Completed is refused while work is unmerged; cancel, limit stop and Failed keep the work and name the branch; an orchestrator that ends without merging.
- Dev app over the debug port, two mock jobs in a scratch repo: cancelled one with real clicks while one task had a commit and the other an uncommitted file (both kept, each task names its branch, no folders left); the other finished after an override (merged, task branches deleted).
- Checks: clippy, fmt, cargo test, lint, typecheck, format, frontend tests, build. Review by Codex (GPT-6-Luna): no finding on the job code that applied; one was dropped, since that path only runs when no worker started.
- Not tested in the app: a real cost limit stop, stopping one agent, light theme, a narrow window.
