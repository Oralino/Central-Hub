# T-127: A new message ends a chat's background workers without asking

- **Type:** change
- **Status:** open
- **Opened:** 2026-12-18 · **Closed:** -
- **GitHub Issue:** -

## Summary
When a Claude Code chat's reply has finished but its background work still runs (subagents, long commands), sending the next message ends that work first. The owner lost work this way on 2026-12-18: a Sonnet worker had been running the app's slow screenshot test suites for about 15 minutes when the owner asked "is it done", and the message stopped it mid-run. The main agent had to resume it, and its test run started over. A short line under the Subagents list ("Sending the next message in this chat ends background tasks") is the only warning, and a question like "is it done" is exactly what an owner sends while waiting.

## Cause
By design since T-055 v1: `send_chat_message` calls `ChatRuns::stop_background_of` (`src-tauri/src/chats/runs.rs`) before it starts the new reply, so two Claude Code processes never share one session. The new reply resumes the same session with `claude -p --resume`, and the old process (still holding the background tasks) is ended first.

## Decision
Not decided yet (owner, 2026-12-18: open a ticket, decide later). Before building, ask the owner: private build, main repo, or both. Options to weigh:
- **Ask first:** when the send would end running background work, show a confirm ("2 workers are still running. Sending ends them. Send anyway / Wait"), with a way to steer instead. Smallest change.
- **Send into the live process:** while the old process is up with its input open, write the message to it (as Steer does during a reply, T-110) instead of starting a new process, so the workers keep running and Claude answers alongside them. Needs the input kept open after the reply, and care with the T-126 follow-up rules.
- **Queue until the workers finish:** hold the message (as Queue does, T-110) and send it when the background list empties, with an option to send now.
- Keep as is, with a clearer warning near the composer instead of under the list.

## Changes
-

## Verification
-
