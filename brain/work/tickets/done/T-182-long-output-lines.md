# T-182: Very long output lines disappeared

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-26 · **Closed:** 2026-12-26
- **GitHub Issue:** -

## Summary
A command that printed one line over 256 KB gave a raw model empty output, marked successful and not cut off. A CLI event over that size was dropped too, which could hide a step or the end of a reply.

## Cause
`read_capped_line` returned an empty line for anything over its limit.

## Decision
Command output keeps the start of a long line and is marked cut off. For CLI events the limit is 16 MB, enough for a file or screenshot in one event; a longer one is still dropped, since half an event can't be read.

## Changes
Branch `fix/T-176-keep-unmerged-work`. `providers/process.rs`, `harness/sandbox.rs` (test). PR #164 (merged). Commits: b95454b "fix: show long command output lines instead of dropping them (T-182)".

## Verification
- New tests: a long line keeps its start for command output and is dropped for CLI events; a real `git` command in the sandbox printing a 300 KB line comes back cut and marked.
- All checks pass (1,136 Rust and 198 frontend tests). Review by Codex (GPT-6-Luna): no findings.
- Not tested: a CLI event over 256 KB from a real tool.
