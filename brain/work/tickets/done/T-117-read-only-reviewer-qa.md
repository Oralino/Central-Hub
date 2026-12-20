# T-117: Reviewer and QA workers never get write access

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-15 · **Closed:** 2026-12-15
- **GitHub Issue:** -

## Summary
Reviewer and QA workers in a build job could write to the code. Only coders (Writer kind) may.

## Cause
The review run launched with the normal "accept edits" permission, and a saved "full access" setting or the one-shot "Allow and retry" applied to every worker. Only an after-the-fact snapshot restore undid a reviewer's edits.

## Decision
`WorkerContext.read_only` is set from the worker's role kind (everything but Writer) and for the review launch. Each launcher enforces it:
- Claude Code: plan mode, no approval broker, and Edit, Write, MultiEdit, NotebookEdit added to `--disallowedTools`.
- Codex and Antigravity: forced to their read-only modes (`Plan`).
- Hub tool loop: `write_file` not offered and refused; `run_command` limited to the sandbox's read-only `git` subcommands.
- One-shot full access is ignored for non-writers.
- `RoleKind::resolve` matches whole words, so "Preview builder" stays a writer.
The snapshot restore stays as a backstop. Rejected: only blocking edit tools (Bash and `bypassPermissions` still wrote).

## Changes
- Merged in PR #109 (2026-12-15).
Branch `fix/read-only-reviewer-qa-workers`. Files: `harness/mod.rs`, `orchestrator/{engine,launchers,review,review_tests,tests}.rs`, `store/model.rs`.

## Verification
- `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` (866 passed), `npm run format:check`, `lint`, `typecheck`: pass.
- `code-reviewer` run; its findings (Claude Code mode, tool-loop `run_command`, role matching) fixed.
- `qa-checker` agent was stopped; the lead ran the same checks and a secret/debug scan by hand.
- Not run: the dev app through the debug port (`cdp.mjs`), so the launch of a real reviewer in each provider is untested. No test builds a Claude Code command for a read-only worker with saved full access.
