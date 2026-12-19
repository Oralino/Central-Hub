# T-115: Job workers must not spawn their own subagents

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-15 · **Closed:** 2026-12-15
- **GitHub Issue:** -

## Summary
A Claude Code worker (e.g. the Sonnet coder) loads the owner's global and project `CLAUDE.md` plus `~/.claude/agents`, which tell the "lead" to run `code-reviewer` and `qa-checker`. It could spawn those itself, so the roles the owner picked in the job panel (e.g. Codex as reviewer and QA) are not the only reviewers.

## Cause
Workers start with `claude -p` and default settings, and the subagent tool (`Agent`, formerly `Task`) is not blocked. The orchestrator's disallow list also lacked it.

## Decision
Block `Agent,Task` with `--disallowedTools` on every Claude Code worker, and add them to `ORCHESTRATOR_DISALLOWED_TOOLS`. Prepend a one-line role rule to the worker prompt. Rejected for now: `--setting-sources project,local` (would drop global rules such as the no-attribution rule in jobs).
Owner waived the QA/reviewer subagents for this change (2026-12-15); the coder still tests it in the dev app.

## Changes
- Merged in PR #106 (2026-12-15).
`src-tauri/src/orchestrator/launchers.rs`, `driver.rs`. Branch `fix/T-115-job-no-subagents`.

## Verification
- `cargo test --lib launchers`, clippy and fmt pass.
- Smoke: `claude -p --disallowedTools "Agent,Task"` told to use the Agent tool answers that it has none.
- Dev-app job run: not yet done.
