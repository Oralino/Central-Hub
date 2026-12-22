# T-134: Start subagents with only what they need

- **Type:** change
- **Status:** done
- **Opened:** 2026-12-21 · **Closed:** 2026-12-21
- **GitHub Issue:** -

## Summary
A hub subagent ([T-130](T-130-cross-model-subagents.md)) started as a full chat: a 53-character brief to Haiku cost 64k tokens before any work (MCP servers 18.7k, tools 14.6k, rule files 13.3k, skills 10k).

## Decision
- **Claude Code engine:** no MCP servers or skills, a short tool list per job, no `Agent` tool, no chat guide. The owner's settings, hooks and sign-in still apply (`--bare` would drop the plan login). A diff reviewer also gets its own short system prompt.
- **Codex:** no skills, apps, plugins or subagents; a diff reviewer gets a short base prompt. MCP servers in the owner's `config.toml` stay: there is no switch for all of them.
- **Antigravity:** only the instructions are trimmed. About 24k tokens are its own; `--include-default-customizations=false` saved 1.5k, not worth it.
- **`diff` on `hub_start_subagent`** (`base`, `head`, `paths`): the hub runs `git diff`. The parent doesn't paste it, the subagent doesn't look for it, and Antigravity, which can't run commands read only, can review too. Over 120,000 characters is refused, never cut.
- `hub_wait_subagent` waits 300 s by default instead of 90: each "still running" costs the parent a turn. Antigravity parents keep 90 s (its tool time limit isn't known).
- Rules ([T-133](T-133-shared-rules.md)) are always sent.

## Changes
`src-tauri/src/rules/deliver.rs` (`arm_subagent`), `subagents/diff.rs`, `subagents/mod.rs`, `subagents/server.rs`. Same branch and PR as T-133; commits: `git log --grep=T-134`.

## Verification
- Dev app, a reviewer with `diff` and a planted bug; all found it with no tool steps. Tokens in: Haiku 5.6k, Codex 5.5k, Gemini Hydrogen 24.6k. Haiku with a 7.4k-token global file: 13.5k. A Haiku QA subagent ran `git log` and has no tool that starts agents; a Codex coder worked in its worktree.
- Review findings fixed: `continue_from` passes on the whole diff; a `head` that isn't checked out is pointed out to the reviewer; `paths` that isn't a list is refused (retested in the app; the first two by reading and unit test only).
- **Open:** Ollama subagents seem to be charged about three times their tokens against the chat's budget (cached input is counted live and only reported at the end); cache reads aren't counted for any provider.
