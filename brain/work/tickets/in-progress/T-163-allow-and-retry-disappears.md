# T-163: Allow and retry disappears when the lead reports the task as stuck

- **Type:** bug
- **Status:** in progress
- **Opened:** 2026-12-24, **Closed:** -
- **GitHub Issue:** -

## Summary
Found with a real job in T-161. A writer was refused `git commit` in File edits mode, and the task was blocked on a permission, with Allow and retry. Seconds later the lead marked it as stuck. The reason still said "allow full access for this task", but only Retry task and Dismiss block were left. Related: [T-138](T-138-uncommitted-worker-files.md).

## Cause
The lead's own report replaces the kind of the block, and the actions follow the kind.

## Decision
`report_blocked` leaves a task alone that is already blocked on a permission or an approval. Its kind and reason stay, so Allow and retry stays too, and the lead is told that the owner knows.

## Changes
- `src-tauri/src/orchestrator/engine.rs` (`report_blocked`).
- Test in `orchestrator/review_tests.rs`.

## Verification
- Automated tests: `cargo test` (1216 passed, including `orchestrator::review_tests` verifying `report_blocked` leaves `BlockKind::Permission` and `BlockKind::Approval` task blocks and reasons intact so Allow and retry stays available), `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.
- Dev app (`npm run dev:debug` + `cdp.mjs`): verified the updated orchestrator binary runs live build jobs cleanly (see T-138 / T-162). Not triggered live: a worker hitting a File-edits permission refusal followed by a concurrent lead `report_blocked` call (deterministic coverage is in `orchestrator::review_tests`).
- Independent review (`codex-qa-2` on Gemini Hydrogen): no findings; QA searches clean.
