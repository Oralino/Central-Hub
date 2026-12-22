# T-136: Send nearly identical rule files once

- **Type:** change
- **Status:** open
- **Opened:** 2026-12-22 · **Closed:** -
- **GitHub Issue:** -

## Summary
Many repositories keep the same rules in `AGENTS.md`, `CLAUDE.md` and `GEMINI.md`, one per tool. The hub sends every agent all of a project's rule files ([T-133](../done/T-133-shared-rules.md)) and leaves a file out only when another one holds exactly its text. Copies that have drifted apart are all sent: more tokens for each agent and subagent, and rules that contradict each other.

Example, [prod-code](https://github.com/alex09x/prod-code) on 2026-12-22: 5,930, 5,801 and 5,226 characters, 6 and 11 differing lines. `AGENTS.md` says hosted CI checks PRs; the other two say there is no hosted CI. An agent would get about 17,000 characters instead of 6,000.

## Decision
Proposed, not settled:
- Compare a project's rule files **in the same folder** only; a nested file adds to its parent's. Global files are never dropped for a project's.
- When two are nearly the same, send one: the agent's own (`CLAUDE.md` for Claude Code, `GEMINI.md` then `AGENTS.md` for Antigravity, `AGENTS.md` for Codex and for models without a file of their own). A file the CLI loads itself always wins, as the hub can't stop it everywhere.
- The Rules row names the file left out and why ("Nearly the same as CLAUDE.md, not sent"), so a missing rule can be explained.
- **Rejected:** merging the texts (no safe way to settle a contradiction); a model call to compare them (cost and delay on every reply); writing to the owner's files.

To settle with the owner:
- How alike is "nearly the same"? Start from the share of equal lines, blank lines and spacing ignored; try 90% on real repositories. Too low drops rules that matter, so prefer sending both when unsure.
- Whether rules found only in the file left out should be sent as an extra block.
- Whether Settings › Rules needs a switch.

## Changes
Expected: `src-tauri/src/rules/mod.rs` (`collect`, `add_file`: the exact check is `have.iter().any(|h| h.contains(&text))`; a new state beside `same`), `rules/tests.rs`, `RuleSource` in `src/chats/api.ts`, `describe` in `src/components/ChatRulesRow.tsx`. Show the owner a mockup of the new Rules row text first.

Watch out:
- `deliver::sent_claude_files`: a file left out must not land in `claudeMdExcludes` in a chat if a `CLAUDE.md` that Claude Code loads imports it (T-133, 2026-12-22). In a subagent, where Claude Code's own loading is off, it has to, or Claude Code loads it itself.
- The text sent decides the rules fingerprint: keep the choice stable between replies, or chats lose their prompt cache.

## Verification
To do: unit tests (drifted copies, a short file that only imports another, two different files, nested folders, each `Loads`); dev app with codewords in three near copies, on Claude Code, Codex, Antigravity and a plain chat; the Rules row.
