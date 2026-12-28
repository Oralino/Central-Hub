# T-207: The agent's messages move into the steps while a reply runs

- **Type:** change
- **Status:** in progress
- **Opened:** 2026-12-28, **Closed:** -
- **GitHub Issue:** -

## Summary
What the agent tells the owner during a reply showed full size, then shrank and moved into the list of steps and thoughts as soon as the next step began. The owner could not follow a running reply.

## Cause
`replyGroups.ts` treated the newest text as the answer and reclassified it as a progress text once anything followed it. `ReplyFold` then listed it with the thoughts and steps, and older replies closed that list.

## Decision
Mockup `brain/design/mockups/chat-messages-redesign.html`, approved by the owner on 2026-12-28.
- A reply shows in the order it came. Messages keep their place and size; the ones before the answer only dim once it is done.
- The work between two messages is one line that names files and commands (`WorkLine`), the same height running, done and closed.
- A switch in the chat's header shows Messages, Steps (default) or Everything, for every chat and after a restart.
- "Show only the answer" hides the rest of a finished reply. The Working row becomes the "Done in" row.
- A failed command stays visible under a closed line. Only Claude Code (and models run through it) reports it: Codex and Antigravity keep no reliable exit code in the history Central reads, so the line would vanish once the reply is saved.
- Rejected: each step's output, as the mockup showed. Central skips tool results because they can be huge; only the end of a failed command's output is kept (1,000 characters).
- Replaces the reply fold (T-097, T-116, T-119, T-167), "Jump to steps" and the thought under the Working row.
- Phone: it shows the same chat view, so it gets the new layout and the switch.

## Changes
Branch `feat/T-207-messages-stay-put`.

## Verification
-
