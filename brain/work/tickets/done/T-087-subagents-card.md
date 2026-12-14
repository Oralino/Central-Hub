# T-087 Subagents card in the Activity panel

- Type: feature · Status: done · Opened: 2026-12-13

## Summary
Subagents spawned by Claude Code or Antigravity were invisible. A collapsible "Subagents" row in the Activity panel (above Background tasks) shows each one: type, state (spawning, working, finished, failed), run time and latest tool step.

## Decision
- Claude Code: the main agent's `Agent`/`Task` tool call is "spawning"; its first tool line (`parent_tool_use_id` set) is "running"; the matching `tool_result` ends it (error = failed). A `run_in_background` subagent stays running until it leaves `background_tasks_changed`. Chosen over `task_*` system events because those shapes are not documented and tool calls are already in the stream.
- Antigravity (shape captured from a real `agy` run, 2026-12-13): a `step_type: "subagent"` step lists `subagent_info.subagents[]` (role, type_name, initial_prompt; conversation_id and log_uri once launched). ACTIVE = spawning, DONE = launched, so running. agy sends no finish event, so each running subagent's own `transcript.jsonl` is read (at most about once a second, on any agy line, and at the result): its newest tool call is the activity and a last plain reply with no tool call means done. Subagents still running when the reply ends are shown failed ("stopped when the reply ended"; assumes agy exits with the reply, not confirmed). A first version guessed the shape from saved transcripts and showed nothing useful.
- One `ProviderEvent::Subagent` upsert by id; field is `agentType` because `kind` is the event tag.
- Background shell commands stay in the existing Background tasks row.

## Changes
`providers/mod.rs`, `claude_cli.rs`, `antigravity.rs`, `process.rs` (allowed after Done); `src/chats/{api,liveRuns,devMock}.ts`, `src/components/SubagentsRow.tsx`, `src/App.tsx`.

## Verification
cargo test (491), clippy, fmt, typecheck, lint, prettier, build pass. Checked live in the dev app by the owner for Claude Code and Antigravity. Code-reviewer pass done (high-risk area).
