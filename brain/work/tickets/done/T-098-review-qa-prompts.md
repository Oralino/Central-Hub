# T-098: "Waiting for you" prompts for review and QA

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-14 · **Closed:** 2026-12-14
- **GitHub Issue:** -

## Summary
On a team with review and QA on, a task that reached Review left the job idling as a blue "Running" with 0 agents.
`start_review` and `run_qa` were only started by a button in the Review tab, and the gate (`review_gate`) then refused to finish.
Nothing told the owner.
Now each step prompts the owner separately: the job shows an amber "Waiting for you" badge, a banner with the action, a Needs you row and one toast per step.

## Cause
Nothing marked the job as waiting when the gate was the only thing left, so the UI showed Running.

## Decision
- **Reuse `JobStatus::Blocked`** with two new block kinds, `ReviewPending` and `QaPending` (no new status, no migration; the inbox, toasts and sidebar already handle Blocked).
- **Nothing starts by itself.** Review prompts first; the QA prompt appears only after the review is approved or skipped.
- **Owner skip per task and step** (`skip_review`, `skip_qa`): one click in a confirm Dialog (the cautious button is focused, Esc cancels, a backdrop click does nothing), no reason field.
  Recorded in `ReviewState.skips` (who, when), shown as "Review skipped by owner" / "QA skipped by owner", and the gate treats a skipped step as satisfied.
  Skipping review removes "Send back" for that task.
- **One central rule:** the pure `gate_block(job)` (`review.rs`) decides the prompt; `BlockBook::sync_gate` applies it after every state change that can matter, and a saved job is normalised on load (`history.rs`).
  `ReviewCap` and `Other` blocks are never overwritten.
- **Job badge** is amber with a pause icon while a prompt is pending; blue stays for running only.
- **No idle timer.** "Stops at provider quota or 30m idle" (`src/jobs/JobMetrics.tsx`) is text only and is not enforced anywhere; while a prompt waits the AGENTS card says "Waiting for you" and claims no countdown.
- Review and QA off: unchanged.
- Rejected: a new job status (more migration, nothing gained); auto-starting QA after approval (owner wants a click per step).

## Changes
Branch `feat/T-097-blocked-task-resume` (shared with T-099, one PR), on top of T-099.
- feat: prompt the owner to run or skip review and QA when a task is ready (backend, 21 new tests).
- feat: waiting-for-you prompts for review and QA in the job view and Needs you (UI, `GatePrompt` and `GateStepper` in `src/ui/`, specs in COMPONENTS.md).
- Docs and screenshots: this ticket and `shots/T-098/`.

Merged in PR #90.

## Verification
CI's 7 checks run locally (see the build report).
Browser dev mock (`/?mock=review-pending`, `qa-pending`, `qa-failed`, `review-changes`, `review-cap`, `review-skipped`, `reviewing`, `qa-running`, `restarted`, `needs-you`).
Screenshots: `shots/T-098/state-1-review-pending.png`, `state-3-qa-pending.png`, `state-7a-skip-confirm.png`, `state-7b-after-skip.png`, `state-8-needs-you.png`.

## Known gaps
- A job saved before this change and loaded after an app restart shows the prompt, but its agents are gone: only Cancel job and Open Review tab work (the reason says so).
- Toasts are OS notifications built by the Rust core; the dev mock has no toast surface, so only the Needs you rows are shown.
- The 30m idle text is not enforced by any code.
- No frontend test runner exists, so the display helpers are covered by typecheck only.
