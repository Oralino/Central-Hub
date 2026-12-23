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
The owner chose approval cards (2026-12-23), over allowing read-only commands. Parked the same day until the side panel (T-151) is finished; no code written yet.

Found by probe (`agy acp`, Gemini Neon low, 2026-12-23):
- A request offers only `allow` (`allow_once`) and `deny` (`reject_once`). The command is in `toolCall.args.CommandLine`. An answer sent late is fine, and after Allow the reply goes on.
- After Deny the turn ends at once with no text, so the card's reason would be lost. A message sent before the turn ended was refused ("waiting for a permission"); sending it after the turn ends is untested.
- In Accept edits and in Plan, a file write was never asked about. Plan mode doesn't stop writes; in Accept edits one landed outside the chat's folder.

Plan for the build:
- Take the request before the parser refuses it, hand it to the approval broker (`approvals/`), and write the answer back through the run's input. The idle limit pauses meanwhile, as for Claude Code.
- `allow_own_tool` (`subagents/parent.rs`) still comes first, so the hub's own tools don't ask.
- A subagent's request shows in the docked card for other chats. Writers ask; reviewers and QA stay refused.
- The cards say "Claude Code" and "Claude CLI" in fixed text; that has to name the agent that asks.

## Verification
To do: the same request in Accept edits gets its answer.
