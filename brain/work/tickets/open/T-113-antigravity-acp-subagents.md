# T-113: Show Antigravity subagents in chats on `agy acp`

- **Type:** bug
- **Status:** open (owner will come back to it)
- **Opened:** 2026-12-14 · **Closed:** -
- **GitHub Issue:** -

## Summary
Since [T-110](../in-progress/T-110-send-while-working.md) moved Antigravity chats to `agy acp`, a reply that spawns subagents no longer shows them as subagent rows (T-087) in the chat and the Activity panel. The launch still shows as an ordinary tool step, so nothing breaks, but the rows with each subagent's role, status and activity are missing.

## Cause
In print mode the hub read subagents from `step_update` events of type `subagent` (`subagent_info.subagents`: role, type_name, initial_prompt, conversation_id, log_uri; see `providers/antigravity.rs` `subagent_step`). The ACP adapter (`providers/antigravity_acp.rs`) has no equivalent: over ACP a launch is a `tool_call` named `invoke_subagent` (tool names pass through, as `run_command` does), but the exact shape of its arguments and of the `tool_call_update` that follows is not known yet.

## What was tried (2026-12-14, no model quota)
- `session/load` of a saved conversation that spawned subagents replays only `user_message_chunk` and `agent_message_chunk` (no tool calls), so it can't show the shape. The conversation file was backed up first and is byte-identical after (SHA-1 checked).
- A renamed copy of a conversation can't be loaded (the file carries its own id).
- The `agy` binary confirms the `invoke_subagent` tool and its options (subagent specs, model options), but not the ACP wire format.

## Next steps
1. With Antigravity quota (Gemini weekly resets 2026-12-17 00:15 UTC), run one real chat in the probe folder that spawns two subagents, through a recording ACP probe (see the probe scripts approach in T-110), and save the `tool_call` / `tool_call_update` lines.
2. In `antigravity_acp.rs`, turn an `invoke_subagent` tool call into `ProviderEvent::Subagent` rows (spawning → running → done or failed), reading each subagent's transcript for its activity as print mode does (`check_subagents`), with unit tests from the recorded lines.
3. Test in the dev app: rows appear, update and end; Stop ends them.

## Changes
None yet.

## Verification
None yet.
