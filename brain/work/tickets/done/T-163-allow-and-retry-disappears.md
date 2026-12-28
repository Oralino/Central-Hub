# T-163: Allow and retry disappears when the lead reports the task as stuck

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-24, **Closed:** 2026-12-28
- **GitHub Issue:** -

## Summary
Found with a real job in T-161. A writer was refused `git commit` in File edits mode, and the task was blocked on a permission, with Allow and retry. Seconds later the lead marked it as stuck. The reason still said "allow full access for this task", but only Retry task and Dismiss block were left. Related: [T-138](T-138-uncommitted-worker-files.md).

## Cause
The lead's own report replaces the kind of the block, and the actions follow the kind.

## Decision
`report_blocked` leaves a task alone that is already blocked on a permission or an approval. Its kind and reason stay, so Allow and retry stays too, and the lead is told that the owner knows.

## Changes
Branch `fix/T-137-open-tickets`, PR #177 (`b8fbd0a`, `32fe489`).
- `src-tauri/src/orchestrator/engine.rs` (`report_blocked`).
- Test in `orchestrator/review_tests.rs`.

## Verification
- Automated tests: `cargo test` (1216 passed, including `orchestrator::review_tests` verifying `report_blocked` leaves `BlockKind::Permission` and `BlockKind::Approval` task blocks and reasons intact so Allow and retry stays available), `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.
- Dev app (`npm run dev:debug` + `cdp.mjs`): ran live scratch job `1798454549-1` (`t163-verify-scratch`) in `"File edits"` mode (`workerPermissions: "acceptEdits"`). Worker `w1` (`gemini-4-carbon`) had `git commit -am t163` refused (`Refused: command Bash`), blocking `task-1` with `kind: "permission"`. The lead then called `report_blocked({ taskId: "task-1", reason: "git commit was refused" })`; `task-1` kept `blocked.kind: "permission"` and the original permission reason, and Needs you kept the `Allow and retry` button (verified via DOM check and screenshot). Restored `workerPermissions: "fullAccess"` and cancelled the test job afterward.
- Independent review (`codex-qa-2` on Gemini Hydrogen): no findings; QA searches clean.
