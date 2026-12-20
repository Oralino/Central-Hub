# T-129: Codex chats show no subagents in the Activity panel

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-20 · **Closed:** 2026-12-20
- **GitHub Issue:** -

## Summary
The owner asked to check that Claude Code, Codex and Antigravity chats show their subagents in the Activity panel's Subagents row (T-087). Claude Code did. Codex never did: a reply that spawned a subagent showed it only as `spawn_agent` / `wait_agent` steps, and the row said "None". Antigravity over `agy acp` didn't either; that part is [T-113](T-113-antigravity-acp-subagents.md).

## Cause
`providers/codex_app_server.rs` (T-110) had no mapping for Codex's multi-agent items, and it dropped every notification from other threads, including the subagent's own.

## Decision
Probe first (`codex app-server`, codex-cli 0.177.4, 2026-12-20, one prompt that spawns one subagent). Codex with multi-agent v2 sends, on the main thread, `subAgentActivity` items: `kind` `started` (with `agentThreadId`, `agentPath` `/root/<name>`, `model`), `interacted`, `completed`, `interrupted`. The subagent's own turn and items arrive on its own `threadId`. Older multi-agent v1 sends `collabAgentToolCall` items (`spawnAgent` with `receiverThreadIds`, `prompt`; any call with `agentsStates`).
- One row per subagent, keyed by its thread id (stable across items, unlike item ids), named from the last part of `agentPath` (`pong_reply` -> "pong reply"), type = its model.
- Notifications on a subagent's thread update only its row: its turn starting makes it running; a command, file change, MCP call or web search it starts becomes its activity. Its text stays out of the main reply, as before.
- One app-server process runs per turn, so a subagent still live at `turn/completed` is marked failed ("stopped when the reply ended"), as Antigravity's print mode does.
- Ended stays ended: a repeated or late item can't reopen a row, except `interacted`, which reopens a done row (the subagent got new input).
Rejected: reading the subagent's rollout file for activity (the live notifications already carry it).

## Changes
Branch `fix/T-129-codex-subagents`, PR https://github.com/Oralino/Central-Hub/pull/126. Commits: `703af6a` fix: show Codex subagents in the Subagents row (T-129); the docs and tickets commit closes it (`git log --grep=T-129`).
- `src-tauri/src/providers/codex_app_server.rs`: `subagent_activity`, `collab_call`, `ensure_subagent`, `change_subagent`, `subagent_notification`; `completed` ends live subagents; three tests from the probe's lines.
- `src-tauri/src/providers/mod.rs`, `src/chats/api.ts`, `src/components/SubagentsRow.tsx`: comments name Codex.
- `brain/engineering/ARCHITECTURE.md`: the Codex adapter's subagent mapping.

## Verification
- `cargo test` (new: `a_v2_subagent_is_listed_follows_its_steps_and_ends`, `a_v1_spawn_call_lists_its_agents_and_states_update_them`, `a_subagent_still_running_when_the_turn_ends_is_stopped`), clippy, fmt.
- Dev app over the debug port (`npm run dev:debug`, `scripts/cdp/cdp.mjs`), in the throwaway probe chats of `cx-t122-probe`:
  - Claude Code (Haiku): "spawn one general-purpose subagent 'List files'" -> the row showed "List files · 1 running" with its activity, then "1 done" after the reply.
  - Codex (gpt-6-luna): "spawn one subagent named list_files" -> "Subagents · 1 done", expanded: "list files · Finished · gpt-6-luna".
  - Antigravity: see T-113.
- QA (`qa-checker`): format, lint, typecheck, cargo fmt, clippy, cargo test (946 passed), secret and debug-leftover searches: all passed.
- Review (`code-reviewer`): fixed a finished subagent that gets new input (`interacted`) staying "done" (test `a_finished_subagent_given_new_input_runs_again`) and v1's `pendingInit` moving a running row back to spawning. Not changed: a subagent live at the turn's end shows "failed · stopped when the reply ended", as Antigravity's print mode does.
- More live tests (2026-12-20, owner asked for every case to be run):
  - Two at once: Claude Code "2 done · Alpha · Beta"; Codex "2 done · alpha · beta · gpt-6-luna".
  - Stop during a subagent (its `ping -n 60` running): Claude Code and Codex rows end "failed"; the Codex row showed the subagent's own step (`ping -n 60 127.0.0.1`) live; no `ping` or `codex` process left.
  - Still running when the reply ends (told not to wait): Claude Code background subagent stays "running · background" after the reply and turns "done" when it finishes; Codex "ping four · failed · stopped when the reply ended", no `ping` left, so the label is true (the subagent runs inside the app-server process, which exits).
  - Codex reusing an existing subagent ("send a new task to slow_ping"): the row ran and finished; Codex sends no model for a reused agent, so its type shows the "subagent" fallback. A spawn with a name the thread already used is refused by Codex ("agent path `/root/slow_ping` already exists") and sends no item: the row correctly stays "None" (the model still claimed it launched).
  - Multi-agent v1: with codex-cli 0.177.4 both `features.multi_agent` and `features.multi_agent_v2` spawn through `subAgentActivity`; `collabAgentToolCall` only comes for `wait`, with empty `agentsStates`. A `spawnAgent` call can't be produced live with this Codex, so that path is kept for older versions and covered by a unit test only.
- Follow-up change from these tests: a row first listed without a model takes it from a later item (test `a_reused_agent_listed_without_a_model_takes_it_later`).
- Second review (`code-reviewer`, on the fixes): `interacted` comes on both start and completion, so it now reopens a row once per item; it also reopens an interrupted (failed) row, which really runs again. Re-tested after the fix: "echo final · gpt-6-luna", done.
- Not tested: light theme (owner: not needed).
