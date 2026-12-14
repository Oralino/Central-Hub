# T-100: The agent's answer after a background subagent never shows

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-14 · **Closed:** 2026-12-14
- **GitHub Issue:** -

## Summary
Reported by a user: whenever Claude Code sends out a subagent, the chat "hangs". The reply looks sent but nothing shows until another chat is opened and this one reopened; then the message is there.

## Cause
Reasoned from the code and the CLI's own protocol notes (Claude Code 2.1.346); not reproduced with a real CLI (the cloud container has no signed-in Claude Code), reproduced in the dev mock.

Claude Code moves a long `Agent` call to the background, or the model starts one with `run_in_background`. The call returns, the reply ends (`result`), and the process stays up for the task (T-055). When the subagent ends, the CLI starts its own next turn to answer its result, and writes it to the session file. That turn never reached the chat:
- `process.rs` forwards only task, subagent, connector and context events once a reply has ended, so the turn's text, steps and its `Done` were dropped.
- `liveRuns.ts` forgot the run as soon as its task list emptied, which comes just before that turn, so its events had no chat either.

The view stayed on the first reply with nothing running, while the answer sat in the session file: reopening the chat loads it. T-086 fixed a neighbour of this (a late `done` clearing a new message) but not the missing turn.

Also: a foreground subagent that the CLI moved to the background showed "Finished" at once, because its tool result ("moved to the background") was read as its end.

## Decision
- An interactive run whose reply ended with `Done` treats a later text, thinking or tool event as the CLI's own next turn: it is forwarded like a reply, and the grace timer is cleared until that turn ends. One-shot runs are unchanged.
- The front end keeps an ended run's chat (`endedRuns`) after its task list empties. A turn event from it starts a live reply in that chat (working line, then "Worked for", then the history reload on `done`), unless a newer message's reply is running there. Sending a new message forgets the chat's ended runs, since the backend ends their processes.
- A spawning or running subagent that appears in `background_tasks_changed` becomes a background one, so it stays running until it leaves the list.
- Rejected: reloading the history on a timer while a task runs (slow, and nothing would show the turn while it streams).

## Changes
- `src-tauri/src/providers/process.rs`: `starts_turn`, follow-up turn forwarding, fake CLI mode `followup` and two tests.
- `src-tauri/src/providers/claude_cli.rs`: `background_subagents` marks moved subagents as background; one test.
- `src/chats/liveRuns.ts`: `rememberEnded`, `TURN_START`, follow-up runs, `detachOldRuns` clears ended runs.
- `src/chats/devMock.ts`: a prompt with "follow-up" plays the whole case.
- Branch: `claude/project-thread-5z0u45`, [PR #88](https://github.com/Oralino/Central-Hub/pull/88).

## Verification
- Dev mock in the browser, prompt "audit the handlers with a follow-up subagent": before the fix the answer never appears; after it, it streams in with the working line and is kept after the history reload.
- `npm run typecheck`, `npm run lint`, `npm run format:check`: pass.
- `cargo fmt --check`; `cargo check --tests` and `cargo clippy --all-targets -- -D warnings` for the Windows target (cross-checked from Linux): pass. `cargo test` not run here (the app only runs on Windows); CI runs it.
- Still to do: one real Claude Code chat on Windows that starts a background subagent.

Screenshots (dev mock, same prompt): [before](../shots/T-100/before.png), the answer never shows; [after](../shots/T-100/after.png), it streams in and stays.
