# T-149: Finished subagents and tasks move into the chat

- **Type:** change
- **Status:** done
- **Opened:** 2026-12-22 · **Closed:** 2026-12-22
- **GitHub Issue:** -

First numbered T-148, which the release pull request had also taken: commits before the renumbering end in `(T-148)`.

## Summary
Subagent cards sat under the newest reply, and a finished task list stayed above the message box. They should stay with the reply that did the work and scroll up with it (owner).

## Decision
Full cards while running; once done, one line that opens, inside the reply ([mockup](../../../design/mockups/chat-finished-cards-proposal.png), owner approved). A writer with changes waiting to merge keeps its card. Cards are placed by send time: history gives user messages `atMs` (Claude Code, Codex, Antigravity). The hub's own history keeps no time, so after a reload their cards go to the last reply without one. Matching tool steps by count was rejected: a failed start would shift every card. Finished task lists are kept for the session only.

## Changes
[PR 141](https://github.com/Oralino/Central-Hub/pull/141), commit `239461e` (feat: keep finished subagents and tasks with their reply). Branch `feat/T-148-finished-cards-in-chat`: `ReplyWork.tsx`, `ChatView.tsx`, `SubagentCards.tsx`, `SubagentParts.tsx`, `ChatTasks.tsx`, `replyGroups.ts`, `liveRuns.ts`, `chats/api.ts`, `chats/model.rs`, `claude.rs`, `codex.rs`, `mod.rs`, `tests/placeInReplies.test.ts`.

## Verification
- typecheck, lint, format check, `npm test` (128), `cargo fmt --check`, clippy: pass. `cargo test`: 1091 passed, 1 failed (`the_agent_check_answers_over_http_for_a_known_run_only`), which passed when run alone.
- Dev app, saved chat with three subagents: the line "3 subagents done" sits in the reply that started them, and a real click opens the three cards.
- Review (Qwen Reviewer, Roster): found the finished list vanishing before a chat exists and landing on the wrong reply after a steer; both fixed, follow-up passed. Checks after the fixes: typecheck, lint, format, `npm test` pass.
- Live run (Antigravity lead, Low and Medium; Qwen reviewer): the subagent line and the finished task line stay in their reply across later messages and handoffs. It found two faults, now fixed and re-tested: lines disappeared or moved after a handoff, and Antigravity history gave no send times (now read from `steps` field 5.1.1). Follow-up review passed.
- Not run: the full running cards during a long subagent, a Claude or Codex lead live, a writer waiting to merge, light theme, narrow window.

## Closed
Merged in [PR 141](https://github.com/Oralino/Central-Hub/pull/141).
