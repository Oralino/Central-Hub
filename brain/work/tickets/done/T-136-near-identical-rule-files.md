# T-136: Send nearly identical rule files once

- **Type:** change
- **Status:** done
- **Opened:** 2026-12-22 · **Closed:** 2026-12-22
- **GitHub Issue:** -

## Summary
Many repositories keep the same rules in `AGENTS.md`, `CLAUDE.md` and `GEMINI.md`, one per tool. The hub sends every agent all of a project's rule files ([T-133](../done/T-133-shared-rules.md)) and leaves a file out only when another one holds exactly its text. Copies that have drifted apart are all sent: more tokens for each agent and subagent, and rules that contradict each other.

Example, [prod-code](https://github.com/alex09x/prod-code) on 2026-12-22: 5,930, 5,801 and 5,226 characters, 6 and 11 differing lines. `AGENTS.md` says hosted CI checks PRs; the other two say there is no hosted CI. An agent would get about 17,000 characters instead of 6,000.

## Decision
Settled with the owner on 2026-12-22:
- Compare a project's rule files **in the same folder** only. Global files and other folders are never compared this way: they may differ on purpose.
- Leave a file out when at least **90% of its own lines** are in a file the agent keeps (blank lines and spacing ignored). Measured on the file left out, because only its lines are lost. Counting against the longer file, the first idea, missed prod-code's `GEMINI.md` (87%), an older `CLAUDE.md` without one paragraph; this way it scores about 97%.
- Kept: what the CLI loads itself, then the tool's own file (`CLAUDE.md` for Claude Code, `AGENTS.md` for Codex and models without a file of their own). Antigravity loads `GEMINI.md` and `AGENTS.md` itself and the hub can't stop it, so there only `CLAUDE.md` can be left out.
- A repeat is judged against what the CLI **really loads**: Codex and Antigravity don't write `@file` imports in, Codex stops at 32 KB of project files and reads `AGENTS.override.md` instead of `AGENTS.md`. This holds for exact repeats too.
- Rules found only in the file left out are not sent. The Rules row names it: "Nearly the same as CLAUDE.md, not sent", with "2 given, 2 skipped" on top. No switch in Settings.
- **Rejected:** merging the texts (no safe way to settle a contradiction); a model call to compare them (cost, delay, and an answer that could change between replies and lose the prompt cache); writing to the owner's files.

## Changes
`src-tauri/src/rules/mod.rs` (`near_copies`, `nearly_in`, `loaded_texts`, state `near` with `like`), `rules/deliver.rs` (near copies in `claudeMdExcludes`; clearer notice when a Codex thread's rules end), `rules/tests.rs`, `src/lib/ruleCount.ts`, `src/components/ChatRulesRow.tsx`, `src/artifacts/SubagentArtifact.tsx`, `src/chats/api.ts`. Evidence: `T-136-chat-rules.png`. Branch `feat/T-136-near-identical-rules`; PR [#130](https://github.com/Oralino/Central-Hub/pull/130); commits: `dbacfde` docs: open a ticket for nearly identical rule files (T-136); `e2bd974` feat: send nearly identical project rule files once (T-136).

## Verification
- **Real files:** 13 public repositories that keep all three files. Most copies were exact; drifted ones scored 96 to 99%.
- **Dev app** (debug port, scratch repositories, a different codeword in each of three near copies): Claude Code gave only `CLAUDE.md`'s, Codex only `AGENTS.md`'s, Antigravity those of its two own files, a plain Ollama chat `AGENTS.md`'s. Claude and Codex subagents, and a build job with a Claude Code and a Codex worker, each gave only their own file's. The Rules row was checked on screen.
- **Import case:** with `AGENTS.md` holding only an `@` import, Codex and Antigravity never saw the imported text (probe). After the fix both got the drifted `CLAUDE.md`.
- **Review** (`code-reviewer`): 3 findings, all fixed: the import case, Codex's size limit and override file (unit test only), the notice in a resumed Codex thread (not tested in the app).
- **Reviews by other models** through Central: Gemini Neon found a loss this change had added (a worker's Claude Code got nothing of an `AGENTS.md` that `CLAUDE.md` imports, when it has a main-agent section in the middle). Fixed by tracking imports by path; retested with a build job, which got every imported rule. It also found that the Rules count called unreadable and empty files "given", fixed in `ruleCount.ts`. GPT-6-Luna: an `AGENTS.md` beside an `AGENTS.override.md` is not sent to Codex. Kept: the override is the owner's own replacement for it.
- **QA:** full checks on the final code pass: `cargo test` 1066 passed, 14 ignored; clippy, fmt, `npm test`, lint, format and build. Mechanical searches by GPT-5.6-Luna: nothing to fix. An earlier full QA by `qa-checker` passed too. Gemini Neon checked the last fixes: nothing left.
- **Not tested in the app:** Strata, build jobs led by another tool, light theme, a narrow window, the subagent tab's count.
- **Second review** of the fixes: they hold. **Known limit**, accepted as very rare: Codex's 32 KB count leaves out an `AGENTS.override.md` and an `AGENTS.md` the hub can't read, so a drifted `CLAUDE.md` in a subfolder could be left out although Codex had no room for the `AGENTS.md` beside it.
- Found on the way: [T-137](../open/T-137-imports-in-codex-and-antigravity.md), [T-138](../open/T-138-uncommitted-worker-files.md), [T-139](../open/T-139-built-in-agents-ignore-subagent-settings.md).
