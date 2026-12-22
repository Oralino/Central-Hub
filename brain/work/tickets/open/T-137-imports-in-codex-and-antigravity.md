# T-137: Rules imported with @file don't reach Codex and Antigravity

- **Type:** bug
- **Status:** open
- **Opened:** 2026-12-22 · **Closed:** -
- **GitHub Issue:** -

## Summary
When a project's `AGENTS.md` (or `GEMINI.md` for Antigravity) pulls in another file with a line like `@docs/rules.md`, Codex and Antigravity see only that line. The imported rules reach neither. The Rules row lists the file as loaded, with the size of the full text. Found while testing [T-136](../in-progress/T-136-near-identical-rule-files.md).

## Cause
The hub treats the file as loaded by the CLI and doesn't send it (`Loads` in `src-tauri/src/rules/mod.rs`). Only Claude Code writes imports in. Probe on 2026-12-22 with a codeword in the imported file: Codex didn't give it, Antigravity answered NONE.

## Decision
Proposed: when a file such a CLI loads has imports, send the imported text as well, and count what the CLI really has in the Rules row.

## Verification
To do: codewords in an imported file, on Codex and Antigravity chats, and on Antigravity subagents and build-job workers.
