# T-127: A new message ends a chat's background workers without asking

- **Type:** change
- **Status:** in progress
- **Opened:** 2026-12-18 · **Closed:** -
- **GitHub Issue:** -

## Summary
When a Claude Code chat's reply has finished but its background work still runs (subagents, long commands), sending the next message ends that work first. The owner lost work this way on 2026-12-18: a Sonnet worker had been running the app's slow screenshot test suites for about 15 minutes when the owner asked "is it done", and the message stopped it mid-run. The main agent had to resume it, and its test run started over. A short line under the Subagents list ("Sending the next message in this chat ends background tasks") is the only warning, and a question like "is it done" is exactly what an owner sends while waiting.

## Cause
By design since T-055 v1: `send_chat_message` calls `ChatRuns::stop_background_of` (`src-tauri/src/chats/runs.rs`) before it starts the new reply, so two Claude Code processes never share one session. The new reply resumes the same session with `claude -p --resume`, and the old process (still holding the background tasks) is ended first.

## Decision
Owner, 2026-12-18: **send into the live process (steer), and warn as well**, in both the main repo and the private build. "Wait" in the confirm keeps the draft. No task list in the chat: it stays in the side panel's Background tasks row (mockup `brain/design/mockups/t127-message-alongside-workers-proposal.html`, approved with that change).

Options that were weighed: ask first only; queue until the workers finish; keep as is with a clearer warning.

Facts checked against the real CLI (Claude Code, stream-json input) before building: a `priority: "next"` user line written after the reply, while a background task runs, starts the CLI's next turn on the same process; a `control_request` of subtype `interrupt` ends only that turn (`result` `error_during_execution`), and the process, its input and the background task survive, so a later message is still answered. The CLI then writes a `[Request interrupted by user]` user line (`interruptedByCancel: true`) to the session.

## Changes
- `ChatRuns::steer` also takes a Claude Code run whose reply ended while it still runs background tasks with its input open (`workers_listening`); otherwise `NOT_STEERABLE` as before (`src-tauri/src/chats/runs.rs`).
- `cancel_chat_run` on such a run sends `interrupt` (`Control::interrupt`, `claude_cli::interrupt_request`) instead of ending the tree, so Stop on an answer given beside the workers spares them. A second Stop while an interrupt is out ends the tree. Between turns nothing is sent.
- `process.rs`: the end of an interrupted turn is `Cancelled`, not `Failed`; the run keeps its input open while tasks run and follows its next turn (`reply_done`). `turn_open` tracks whether a turn runs, and a new turn clears a stale interrupt.
- `claude.rs`: the transcript reader skips the CLI's interrupt line.
- Frontend: `steerMessage` targets the run listing background tasks when no reply runs (`liveRuns.ts`); `runMode` records the mode the chat's process started in; the stopped note says "Background tasks keep running." when they did (`spared`); an unread steer goes back to the queue once the task list empties. ChatView: a "N workers still running. Your message goes to Claude alongside them." line above the input; Enter steers into the workers; attached files, a pending model change or another permission mode open "End N running workers?" (Wait keeps the draft, "End them and send" sends the old way); queued messages drain into the workers too, and a refused one pauses the queue instead of looping. The side panel's Background tasks hint now reads "They keep running when you send a message."
- Tests: `the_interrupt_marker_is_not_a_prompt`; an ignored real-CLI test `real_cli_steer_and_interrupt_after_the_reply_spare_the_task` (passes, about $0.02).

## Verification
Dev app (`npm run dev:debug`, driven with `scripts/cdp/cdp.mjs`, scratch folder `t114-thinking-test`, Haiku, Full access):
- A reply that left `sleep 150/200/240` running: the line above the input and the new side panel hint show (screenshot). "is it done?" was steered in and answered; the worker kept running (timer went on).
- Stop on a long steered answer: the answer stopped with "Stopped. Background tasks keep running."; the worker kept running; the next message was answered beside it.
- A pending model change and a changed permission mode (Plan only) each opened "End 1 running worker?" with the worker named; Wait (Enter, focused) and Esc kept the draft and the worker; going back to the same mode sent straight in; "End them and send" ended the worker, removed the line and switched the model.
- After a reload, the history shows no "[Request interrupted by user]" bubble.
- Worker stopped from the side panel: the line went away and the next message went out as a normal reply.
- Regression: Steer during a running reply (T-110) still works.
- Real CLI: the ignored test above passes; `cargo test` 883 passed; clippy, `cargo fmt --check`, lint, typecheck and Prettier clean.
- `qa-checker`: all checks passed (one known orchestrator timing flake passed on re-run). `code-reviewer`: 8 findings; fixed the queue retry loop, the permission mode mismatch and a stale interrupt flag, all re-tested in the dev app; the others checked and not real or harmless (send failure already maps to `NOT_STEERABLE`; event order makes `spared` reliable).
- Rebased onto `fix/T-126-hang-detection` (owner, 2026-12-18: T-127 goes on top of T-126, its PR after T-126's). Merged with T-126's rules: `cancel_chat_run` keeps returning whether the run is live (an interrupt with no turn running sends nothing and returns false, so the chat ends the reply itself); a spared Stop ends only the foreground subagents; the follow-up grace still applies after an interrupted turn. Re-tested in the dev app on the rebased branch: steer, Stop (worker kept), steer after Stop, and the worker then ending by itself, whose follow-up turn ("The background sleep 200 finished") arrived and the chat did not hang. `cargo test` 894 passed; the real-CLI test passes.
- Second `code-reviewer` pass on the merge: nothing significant. Fixed its point that any failure racing an interrupt became a stop: only the interrupt's own result (`error_during_execution`, `is_interrupted_result`, with a parser test) does; re-tested Stop in the dev app. Known edge, not handled: a message steered during the CLI's own follow-up turn, then stopped before Claude read it, goes back to the queue but may still be read by the live process.
- Not tested: the race where the last task ends at the moment of sending (falls back to a normal send by code path only); attached files (native file picker, same path as the model change, tested); light theme; a narrow window.
