# T-139: A CLI's own agents ignore Settings › Subagents

- **Type:** bug
- **Status:** open
- **Opened:** 2026-12-22 · **Closed:** -
- **GitHub Issue:** -

## Summary
With Subagents on, a Claude Code chat gets Central's subagent tools, but keeps Claude Code's own `Agent` tool too. Rule files and habit make it use that one, so it runs Claude models only, whatever the owner set to Read or Read and write. On 2026-12-22 a chat on this repository ran `code-reviewer` and `qa-checker` (Haiku) that way, although Haiku was not enabled. Anyone who downloads Central can meet the same.

## Cause
`subagents/parent.rs` adds the `central_agents` tools; nothing takes the `Agent` tool away in a chat (`--disallowedTools` is used only for build jobs and subagents). Central's text tells the agent when its tools are useful, not that they replace the built-in ones. This repository's `CLAUDE.md` also asks for `qa-checker` and `code-reviewer` by name.

## Decision
To settle with the owner. Proposed:
- With Subagents on, start Claude Code chats without the built-in `Agent` tool, so every subagent goes through Central and its settings. Text alone is not enough: an agent can ignore it.
- Rule files that name an agent (`code-reviewer`) still work: Central's text says to start the nearest role on an enabled model.
- Prefer a different provider than the chat's own for reviews.
- Check whether Codex's and Antigravity's own agents need the same.
- Watch out: agents that only read the web or search (`Explore`, `web-fetch`) go away with the tool.
- Change this repository's `CLAUDE.md` so the QA and review steps run on enabled models through Central.

## Verification
To do: a chat asked for a review with only Gemini and Codex enabled uses one of them; with Subagents off, the built-in agents work as before.
