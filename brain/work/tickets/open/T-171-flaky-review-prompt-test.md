# T-171: A job review test fails now and then under load

- **Type:** bug
- **Status:** open
- **Opened:** 2026-12-25 · **Closed:** -
- **GitHub Issue:** -

## Summary
`orchestrator::review_tests::running_the_review_clears_the_prompt_and_an_approval_asks_for_qa_without_starting_it` sometimes counts 2 blocked status changes instead of 3 (`[Running, Blocked, Running, Blocked, Running]`, `review_tests.rs:1188`). Found while testing [T-170](../in-progress/T-170-open-project-html.md): it failed in 2 full runs of that branch. Unchanged `main` (06b8d82) passed 2 full runs, but failed the same way 2 times in 60 when 10 copies of the test ran at once, so T-170 did not cause it. It can turn CI red.

## Cause
Likely, not confirmed: `emit` in `orchestrator/engine.rs` calls the status hook after the job lock is released, so the hooks of two threads can land in another order than the changes, and the test's `dedup` then merges two Blocked entries. If so, a Windows notification could also follow an outdated status.

## Decision
TBD

## Changes
TBD

## Verification
TBD
