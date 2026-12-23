# T-140: Antigravity's research helper fails in Accept edits

- **Type:** bug
- **Status:** open
- **Opened:** 2026-12-22 · **Closed:** -
- **GitHub Issue:** -

## Summary
In an Antigravity chat in Accept edits, `research` tries to search with a shell command. Central refuses the command, the reply ends and the helper is listed as "stopped when the reply ended". Four of four tries on 2026-12-22 (1.6.2, Gemini Hydrogen); in Full access it answers. Found while testing [T-139](../done/T-139-built-in-agents-ignore-subagent-settings.md), whose check doesn't look at shell commands.

It also stops a coder: on 2026-12-23 Gemini Neon, a writer on the chat's team, ran `Get-ChildItem` to list the tests, was refused, and ended without writing anything. It finished the same task when told to use no shell commands. The message then said "it runs read only", which is wrong for a writer: `subagents/mod.rs` adds those words to every refusal.

## Cause
The hub answers Antigravity's request to run a command with a refusal outside Full access (`providers/antigravity_acp.rs`), as it can't ask the owner there.

## Decision
To settle: ask the owner through the approval cards, as Claude Code chats do, or allow read-only commands.

## Verification
To do: the same request in Accept edits gets its answer.
