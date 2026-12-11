# T-032: Flaky test `cancel_single_agent_stops_only_that_worker`

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-11 · **Closed:** 2026-12-11
- **GitHub Issue:** -

## Summary
CI on PR #18 failed: `orchestrator::tests::cancel_single_agent_stops_only_that_worker` saw task 1 in `Review` instead of `Failed`. It passed locally and on earlier CI runs. The code under test was not changed by PR #18.

## Cause
The test assigned w1's task, then assigned w2's task, then cancelled w1. `assign_task` creates a git worktree synchronously, which can take seconds on the Windows CI runner; w1's mock reply (60 ms per word) finished during w2's assign, before the cancel. A test-only timing assumption: `cancel_agent` itself is sound (the worker is registered synchronously in `assign_task`, and a late `register` on a cancelled token fires at once).

## Decision
Assign w2 first, then w1, and cancel w1 immediately after its assign returns, so both workers run together when the cancel lands and no slow step sits in between. The test still checks that only w1 is stopped.

## Changes
`src-tauri/src/orchestrator/tests.rs`. Branch `feat/T-022-sidebar-quota-antigravity` (PR #18).

## Verification
The test passed 5 times in a row alone, and the full suite passed (223). CI on PR #18.
