# T-113: Show Antigravity subagents in chats on `agy acp`

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-14 · **Closed:** 2026-12-20
- **GitHub Issue:** -

## Summary
Since [T-110](../done/T-110-send-while-working.md) moved Antigravity chats to `agy acp`, a reply that spawns subagents no longer shows them as subagent rows (T-087) in the chat and the Activity panel. The launch still shows as an ordinary tool step, so nothing breaks, but the rows with each subagent's role, status and activity are missing.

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

## Decision (2026-12-20, with [T-129](T-129-codex-subagents.md))
Probe (`agy acp`, Gemini Neon, one prompt that spawns one subagent): the launch is a `tool_call` named `invoke_subagent` with `args` `{Model, Prompt, Role, TypeName}`, then a `tool_call_update` with `status: completed` once agy has launched it. Nothing more about the subagent comes over ACP: no conversation id, no transcript path, no end event. The main agent's next step (its answer) comes after the subagent reports back.
The report is in the session's conversation file (`~/.gemini/antigravity-cli/conversations/<session>.db`) as a step of type 101:
- `[Message] ... sender=<subagent id> ... Message from <Role> (<TypeName>)` when the subagent sends its result (`send_message`);
- `[Message] ... sender=system ... content=Subagent <id> has gone idle. This was the subagent's most recent response: ...` when it just answers and stops.

So `antigravity_acp.rs` now:
- lists a row per `invoke_subagent` call (id = tool call id, name = Role or the prompt's first line, type = TypeName): spawning, then running when the call completes, failed if it fails;
- reads the conversation file read-only for type-101 steps after the step the session had reached when this reply's first subagent appeared (so an earlier reply's reports don't count), at most about once a second on the stream and once more when the reply ends. Each report's subagent id is bound to one row: a signed message binds it to the first unbound row with that `Role (TypeName)`, in launch order; an idle notice ends the row already bound to its id, or binds when exactly one row is still unbound (it can't tell two apart). Failed rows take no report. A bound row is done. The file is read with a 100 ms lock wait on the reader thread; a locked file reads as "no reports yet", and a baseline that couldn't be read is read again before any report counts;
- marks a row still running when the reply ends as failed ("stopped when the reply ended"): the `agy acp` process exits with the reply.

Rejected: guessing "done" from gaps in the `step-N` message ids (tool steps and report steps both leave gaps); reading the subagent's own transcript for activity (ACP gives no path; the row shows no activity line for Antigravity).

## Changes
Branch `fix/T-129-codex-subagents`, PR https://github.com/Oralino/Central-Hub/pull/126. Commits: `90487a8` fix: show Antigravity subagents in agy acp chats (T-113); the docs and tickets commit closes it (`git log --grep=T-113`).
- `src-tauri/src/providers/antigravity_acp.rs`: `AcpSubagent`, `last_step`, `Report`, `subagent_reports`, `report`, `with_conversations`, `subagent_call`, `check_subagents`; `finish` ends live rows; four tests.
- `src-tauri/src/extensions/roots.rs`: `agy_cli_conversations`. `src-tauri/src/chats/runs.rs`: the three `agy acp` parsers get it.
- `brain/engineering/ARCHITECTURE.md`: the ACP adapter's subagent mapping.

## Verification
- `cargo test` (new: `a_subagent_is_listed_launched_and_done_once_it_reports_back`, `a_subagent_that_never_reported_ends_with_the_reply`, `an_idle_subagent_is_done_and_one_agent_never_ends_two_rows`, `reports_are_read_from_messages_and_idle_notices`), clippy, fmt.
- Dev app over the debug port, probe chat "Antigravity Baseline Test" (`cx-t122-probe`), Gemini Neon:
  - before the fix: the reply showed "Used invoke_subagent", the Subagents row stayed "None";
  - first build: the row appeared live ("Ponger · Working · research") but ended "failed" although PONG came back: that subagent reported with an idle notice, not a signed message; the matching was extended to idle notices;
  - final build: "Ponger2" listed while running, then "1 done · Finished · research" with the answer PONG.
  - after the review fixes: "Ponger3" again listed, then "1 done · Finished".
- QA (`qa-checker`): format, lint, typecheck, cargo fmt, clippy, cargo test (946 passed), secret and debug-leftover searches: all passed.
- Review (`code-reviewer`): fixed an idle notice ending the wrong one of two subagents (new test `an_idle_notice_never_ends_the_wrong_one_of_two`), a locked file giving a baseline of -1 (an earlier reply's reports would count), the 500 ms lock wait on the reader thread (now 100 ms), failed rows taking reports, and a label cut inside a multi-byte character. Not changed: a report written after the reply's end (the agent answers only after the report, so it is written first; seen in every live run); a failed reply leaving rows live (`liveRuns.ts` ends a failed reply's subagents).
- More live tests (2026-12-20, owner asked for every case to be run):
  - Two at once: "2 running · Alpha · Beta", then "2 done". Beta reported before Alpha and both signed their messages, so each was matched by sender, not by launch order.
  - Stop during a subagent (a 3000-word story): the row ended "failed"; no `agy.exe` left; the subagent's own conversation file stopped changing at the moment of Stop, so it really ends with the process.
  - Told not to wait: `agy acp` kept the reply open until the subagent finished (74 s), then the row was "done" from the subagent's own idle notice (its id matched). So over ACP a subagent only outlives a reply through Stop.
  - Earlier review point checked live: the report is always written before the reply ends (in every run the answer came after it).
- Second review (`code-reviewer`, on the fixes): fixed bindings being rebuilt on every pass, which let a row ended by an idle notice block the next subagent's idle notice (bindings are now kept on the row; test `a_row_ended_by_an_idle_notice_stays_bound_for_the_next_subagent`). Accepted, not changed: if the first baseline read is locked and a very fast subagent reports before the retry, its report is missed and the row ends "failed"; an idle notice from an agent the row list doesn't know (a subagent's own subagent) could end the only unbound row early. Neither happened in any live run. Re-tested after the fix: "Gamma" and "Delta" at once, 2 running, then 2 done.
- QA after the fixes: see the PR.
- Found while testing: each subagent has its own conversation file named by its id (`<id>.db` next to the session's), which could later give Antigravity rows an activity line. Not done here.
- Not tested: the Antigravity app's own conversation folder (`agy acp` writes to the CLI folder); light theme (owner: not needed).
