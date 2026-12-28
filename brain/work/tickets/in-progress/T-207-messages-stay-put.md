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
- New: `src/ui/WorkLine.tsx`, `src/chats/steps.ts` (the words for steps, from `ActivityTrail.tsx`), `src/chats/workView.ts`, `src/components/WorkingIndicator.tsx`, `src/components/chat/ChatViewControls.tsx`.
- Rewritten: `replyGroups.ts` (a reply is a list of parts in order), `ReplyView` in `ChatTranscript.tsx`, `useFollowEnd.ts`.
- Rust: `ProviderEvent::ToolFailed` and `Message.failed`, from Claude Code's live output and its session files.
- Removed: `ReplyFold.tsx`, `foldSections.ts`, `foldPreference.ts`, `ActivityTrail.tsx`, their tests, the always-on `foldDecided` and `foldAnswered` options, the unused tool icons in `ChatTranscript.tsx`, and the header's "Running" badge (the Working row and the side panel show the time).

## Verification
- Dev app over the debug port, with a real Claude Code chat (Haiku 5.5) in a scratch folder, archived afterwards. A reply with three steps and messages between them, sampled every 30 ms from sending until after the history reload: no message moved or vanished. `ls ./missing-file` stayed visible as failed; the same command failing twice was marked twice. Scrolled up while text streamed: the view stayed and "Jump to latest" showed. The three views, the kept choice after a page reload, a narrow header (545px), Charcoal and light colours.
- Browser mock: the same measurement in a chat that switched models. It found a 20px jump when the model's name arrived, fixed by moving the name to the last row. "Show only the answer", the failed output and "Jump to latest" were clicked there.
- Checks: 243 frontend tests, 1218 Rust tests, typecheck, build, ESLint, Prettier, `cargo fmt --check`, clippy.
- Review by Gemini Hydrogen: six findings, five fixed, one rejected (an ended empty thought is always the newest part, so dropping it moves nothing).
- Not tested: the phone app (same chat view, header wraps there), a live Codex or Antigravity reply, a live approval or question card.
