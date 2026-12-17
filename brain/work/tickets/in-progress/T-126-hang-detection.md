# T-126: Chats keep "working" after a subagent or a command is done

- **Type:** bug
- **Status:** in progress
- **Opened:** 2026-12-17 · **Closed:** -
- **GitHub Issue:** -

## Summary
The owner, over many sessions: the hub sometimes can't tell that a subagent or a terminal command is done. The chat looks like it is still working, nothing can stop it, and it can stay that way forever. The owner saw it in three places: the chat's Working state, subagents and background tasks, and commands that never end.

## Cause
Three separate gaps, all found by reading the code and confirmed with real Claude Code 2.1.341 runs (`claude -p --input-format stream-json` with the hub's flags) and failing tests:

1. **Subagent rows say "Working" forever.** A background subagent was marked finished only when it left the CLI's background list, matched by its **description text**, and the sweep at the reply's end skips background subagents. When the list's description differed, the row never ended. Neither a stopped nor a crashed run ever ended its subagents in the chat window: Stop kills the process, but the Subagents row kept counting and has no Stop of its own, so the owner saw a live row nothing could reach. Meanwhile the CLI sends the exact signal: `system/task_started` (task id ↔ `tool_use_id`) and `system/task_notification` (`tool_use_id`, `status`), which the parser ignored.
2. **The answer after a background task could be cut off.** When the last background task ends after the reply, the CLI starts its own next turn to answer it, beginning with a new `system/init` line. The hub closed the input and gave the process the normal 10 s grace. A slow model on a long chat can take longer than that to start the turn, so the hub killed the CLI and the agent never said the subagent or command was done.
3. **A command that leaves a process behind never ends.** `process::start_inner` treated end of stdout as the end of the run. A command that starts something that keeps running (a dev server, `start /b ...`) exits, but the leftover process inherits and holds the output pipe, so the hub saw no end: forever for a leftover that keeps printing (the idle timer never fires), 30 minutes in a chat otherwise. This affects the hub's own shell tool for raw models, chats, build-job workers and every other CLI the hub runs. Reproduced: `cmd /c "start /b ping -n 30 127.0.0.1 >nul & echo hi"` printed `hi` and exited at once, and the run had still not ended after 15 s.

## Decision
- **Exact subagent ends** (`providers/claude_cli.rs`): the parser handles `task_started`, `task_updated` and `task_notification` (after `init`; the T-122 resume-notice rule stays first). A subagent ends on its call's final status: completed is done, failed/killed/stopped is failed. The background-list match uses the task id once `task_started` named it, and falls back to the description for older CLIs. A subagent's own shell tasks (`owned_by_subagent`) name no subagent call, so they change nothing.
- **The chat window closes out what can no longer report** (`src/chats/liveRuns.ts`, `src/chats/subagentEnd.ts`): Stop marks every live subagent failed (the whole process is gone); a failed reply marks its foreground subagents failed; an empty background list from a run with no turn running marks its background subagents done.
- **Follow-up grace** (`providers/process.rs`): when the last background task ends after the reply, the run waits up to `FOLLOW_UP_GRACE` (120 s) instead of `grace` before ending the process. The input is still closed at once, so a CLI with nothing more to do exits by itself as before; only a CLI that hangs waits longer.
- **End with the process, not with its leftovers** (`providers/process.rs`): the started process is waited on by its own thread. Once it has exited, the watchdog ends the job when output has been quiet for 1 s, or 3 s after the exit at the latest; the reader then sees the pipe close and the run ends normally (same terminal events, same exit code). Leftovers were already killed when a run ended (`job.terminate()` after the wait); now the run no longer waits on them first.
- Rejected: a shorter chat idle limit (30 min) as the fix. It would cut off long silent tool calls, and it does not cover a leftover that keeps printing.
- Risk noted: a launcher that starts its real program and exits at once, leaving that program on the hub's pipe, would now be ended after the drain. No provider launches that way (all run `claude.exe`, `agy.exe`, `node`, `python` directly, or through a `.cmd` shim that waits). Measured 2026-12-17: `agy models` exits 4.02 s after start with its pipe closing at 4.01 s; `codex --version` (`codex.cmd`) and `claude --version` exit as their pipe closes.
- The chat window's rules only touch subagents of the event's own run: a stop or failure ends them only when no other run is live in the chat, and an empty list only when that run listed the chat's background tasks (review).
- `follow_up` is set only after a reply that ended well; after a failed one the CLI starts no next turn, so the normal `grace` applies (review).
- Left as is (review, minor): a subagent that ended can't be reopened by a later `task_started` for the same call (as before T-126, an ended row stays ended); `task_ids` is not pruned (one entry per task of one process).
- Separate, not in this ticket: the Subagents row says "Working" while its subagent waits on an approval (the sidebar says Blocked); after Stop in a new chat, the prompt was drawn twice in the window although Claude Code's session holds it once.

## Changes
Branch `fix/T-126-hang-detection`.
- `src-tauri/src/providers/process.rs`: exit-watcher thread, `child_exited_at` and `follow_up` in `Watch`, `FOLLOW_UP_GRACE`, `EXIT_DRAIN_QUIET`, `EXIT_DRAIN_MAX`; tests `a_leftover_process_holding_the_pipe_does_not_hold_the_run`, `a_slow_follow_up_turn_after_the_last_task_is_not_cut_off` (both fail without the fix).
- `src-tauri/src/providers/claude_cli.rs`: `task_ids`, `task_started`, `task_updated`, `task_ended`; task-id match in `background_subagents`; tests `background_subagents_end_on_their_task_notification`, `a_background_subagent_leaving_the_list_ends_by_its_task_id`.
- `src/chats/subagentEnd.ts` (new), `src/chats/liveRuns.ts`; test `tests/chats/subagentEnd.test.ts`.
- `src-tauri/src/harness/sandbox.rs`: test `run_command_returns_when_the_command_exits_even_if_a_child_keeps_printing` (the hub's shell tool; a child printing every 0.25 s for 30 s after its command exited).
- `claude_cli.rs` test helper `ends()` drains events until the stream closes: since Claude Code 2.1.341 the CLI's next turn opens with a new `init`, so four real-CLI tests already failed on unmodified main.

## Verification
- Real CLI captures (Claude Code 2.1.341, Haiku): a background shell task, one background subagent, and two background subagents, with the hub's stdin handling (input closed when the list empties). They showed the `task_*` lines, the new `init` at the CLI's own next turn, and a next turn started while another subagent still ran.
- Checks: `cargo test` 887 run, 886 passed, 1 failed: `orchestrator::review_tests::a_task_reaching_review_blocks_the_job_with_the_review_prompt`, the known load flake (also on main), passed 5 of 5 alone. Clippy with `-D warnings`, `cargo fmt --check`, `npm test` (77), typecheck, lint, format check: clean.
- Real Claude Code (ignored tests, `cargo test real_cli -- --ignored`): all 6 Claude CLI ones pass through the changed runner. `real_cli_smoke` not run (needs a throwaway chat id set by hand).
- Dev app (`npm run dev:debug`, `scripts/cdp/cdp.mjs`, new test chats on Haiku in a test folder, real clicks and typing):
  1. Background subagent that runs a command: it waited on its `ping` approval (allowed once), then the row went "1 running" to "1 done", Background tasks to None, and the agent's own next turn ("DONE") arrived; the chat ended idle.
  2. Foreground subagent, Stop while it ran: the row shows "1 failed" (before: "Working" forever), the reply shows "Stopped", no Stop button left, no `PING.EXE` left running.
  3. On the final build (after the review fixes): background subagent without tools, "1 done", its follow-up reply arrived, chat idle.
- Not run in the dev app: the hub's own shell tool (raw-model Hub chats), as no local model is installed; covered by the sandbox test above. Antigravity and Codex chats, light theme and narrow windows not tested (no UI layout changed).
- QA (`qa-checker`): all checks passed. Review (`code-reviewer`): 2 should-fix items fixed (test `cfg` attributes; run-id guards in the chat window), 1 consider fixed (`follow_up` after a failed reply), the launcher concern measured (above), the rest left as noted in Decision.
