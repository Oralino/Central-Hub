# T-133: Every agent follows the same rules

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-21 · **Closed:** 2026-12-21
- **GitHub Issue:** -

## Summary
Global and project rules should reach every agent in Central, whatever model runs it. Before, each CLI followed only its own files: Claude Code `CLAUDE.md`, Codex `AGENTS.md`, Antigravity `AGENTS.md` and `GEMINI.md`, plain chats none (probed with codewords).

## Decision
- **Owner, 2026-12-21:** global rules apply to all agents; subagents always follow the project's rules; it must work for anyone, not one setup; new ticket, delivered in PR #127 with [T-130](T-130-cross-model-subagents.md). Mockup approved: [shared-rules-proposal.html](../../../design/mockups/shared-rules-proposal.html).
- Settings › Rules links a file, takes typed rules, or both. Nothing is linked by default; rule files of installed tools are offered. Files are read for each reply and never edited.
- Project rules: `AGENTS.md`, `CLAUDE.md`, `.claude/CLAUDE.md`, `GEMINI.md`, from the repository root down to the chat's folder. Global first; the project wins a conflict.
- Sent through each agent's instructions, only what its CLI doesn't load itself. Build-job workers and orchestrators get them too.
- `<!-- main agent only -->` under a heading keeps a section from subagents and workers. Antigravity loads its own files whole, so there the marker works only in files the hub sends.
- **Rules changed mid-chat:** Claude Code and Codex keep the instructions a session started with. A Claude Code chat whose rules changed is resumed with `--system-prompt-snapshot off` (2.1.354 or later); a Codex chat gets them through `thread/inject_items` before its turn.
- Links and `@file` imports must stay inside the project (or the linked file's folder), so a cloned repository can't send other files to a model. 512 KB at most.
- Rules that would fill more than half of an Ollama or Strata model's window stop the start with a message.
- **Rejected:** leaving the global file out of subagents; copying rules into each tool's config (edits the owner's files, copies drift); turning off all `CLAUDE.md` loading for subagents (dropped files the hub doesn't read).

## Changes
`src-tauri/src/rules/` (`mod.rs`, `deliver.rs`, `tests.rs`), `store/model.rs` (`RulesSettings`), wiring in `chats/runs.rs`, `orchestrator/launchers.rs`, `orchestrator/driver.rs`, `subagents/mod.rs`; `src/settings/RulesSettings.tsx`, `src/components/ChatRulesRow.tsx`, `src/artifacts/SubagentArtifact.tsx`. Evidence: `T-133-settings-rules.png`, `T-133-chat-rules.png`. Branch `feat/T-130-cross-model-subagents`, PR [#127](https://github.com/Oralino/Central-Hub/pull/127); commits: `git log --grep=T-133`.

## Verification
- Dev app (debug port, scratch repository, cheapest models), codewords in a linked file, typed rules, `CLAUDE.md` (one section main agent only) and `GEMINI.md`: Claude Code, Codex, Antigravity, Ollama on Claude Code and a plain Ollama chat each listed every codeword. Claude, Codex and Gemini subagents listed all but the main-agent-only one. After a rule changed mid-chat Claude and Codex gave the new word; Gemini gave the new and the old one.
- Settings: typed rules save on leaving the box, sections table, missing file warning, wrong file type, relative path and over 40,000 characters refused; rules too big for a 64k model refused. The chat's Rules row lists the files and opens one.
- QA (`qa-checker`) passed. Review (`code-reviewer`): 9 findings. Fixed: Claude subagents lost `.claude/CLAUDE.md` and an unlinked `~/.claude/CLAUDE.md`; build jobs skipped the size check; a file imported by `CLAUDE.md` was sent again; the Rules row was wrong for Strata at small contexts; the diff findings in [T-134](T-134-lean-subagents.md). Fixes retested in the dev app (Claude and Codex subagents). After them: `cargo test` 1035, `npm test` 117, clippy, fmt, typecheck, lint, format pass.
- **Not tested in the app:** build jobs, Strata, Ollama subagents, a rule change in an Ollama chat, light theme, a narrow window.
- **Known limit:** a writer's worktree has only committed files, so a rule file git ignores doesn't reach it.
- **After the PR (2026-12-22):** Claude Code since 2.1.277 reads a project's `AGENTS.md` itself when there is no `CLAUDE.md`, so it got that file twice (probe). The hub now sends it and lists it in `claudeMdExcludes`, for chats, subagents and build jobs: right whatever the version or the owner's settings. Not a file that a loaded `CLAUDE.md` imports: an excluded file is dropped from the import too (review finding, probe). An exclude list of the owner's still counts (probe). Dev app: a Claude chat in a project with only `AGENTS.md` had its codeword once. Rule files in `~/.gemini/config` are offered in Settings and known as Antigravity's own (no such file on the test PC, so only by reading). The project rules text now says that they add to the global ones.
