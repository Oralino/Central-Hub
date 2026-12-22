# T-140: Antigravity's research helper fails in Accept edits

- **Type:** bug
- **Status:** open
- **Opened:** 2026-12-22 · **Closed:** -
- **GitHub Issue:** -

## Summary
In an Antigravity chat in Accept edits, `research` tries to search with a shell command. Central refuses the command, the reply ends and the helper is listed as "stopped when the reply ended". Four of four tries on 2026-12-22 (1.6.2, Gemini Hydrogen); in Full access it answers. Found while testing [T-139](../in-progress/T-139-built-in-agents-ignore-subagent-settings.md), whose check doesn't look at shell commands.

## Cause
The hub answers Antigravity's request to run a command with a refusal outside Full access (`providers/antigravity_acp.rs`), as it can't ask the owner there.

## Decision
To settle: ask the owner through the approval cards, as Claude Code chats do, or allow read-only commands.

## Verification
To do: the same request in Accept edits gets its answer.
