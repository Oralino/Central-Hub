# T-097: Chat declutter: one fold per reply, changed-files bar behind the message box

- **Type:** change
- **Status:** done
- **Opened:** 2026-12-14 · **Closed:** 2026-12-14
- **GitHub Issue:** -

## Summary
A long reply leaves many grey rows in the chat: one "Thought for 1s" row per thought, progress messages, and one "Allowed Bash …" line per approved command. Then the "Edited N files" card and the "Live component" cards take three big boxes at the bottom of the chat, although everything they show already lives in the side panel.

## Decision
Owner picks, from `brain/design/mockups/chat-declutter-proposal.html` and `chat-tray-motion.html` (2026-12-14):

- **Thinking steps: option B, one fold per reply.** Thoughts, progress messages and decided approvals of a reply fold into one closed row ("Worked for 3m 12s · Thought 11s · Ran 12 commands · 3 updates"). Only the final answer stays outside. While a reply runs, the fold is open with a live status row. Pending approval and question cards stay full size. Rejected: A (one row per run of steps; still several rows per reply), C chips, D Activity tab, E timeline, F density switch.
- **Edited files: option 1 + hide, motion S3.** The cards leave the chat. A slim bar docked on top of the message box shows "7 files changed +214 −38 · previews · Review", opens to the file list, and every item opens in the side panel. A ⌄ button slides the bar down behind the message box; a lip on the right of the box's top edge then rises from behind it; clicking the lip reverses it. Motion has a small spring overshoot when things come up. **Closed (lip only) by default in a chat**, remembered per chat. New edits while hidden put a pulsing dot on the lip, they don't open the bar. "Undo all" left out (git safety). Rejected: Worked-line link, toasts, summary under the answer, side-panel rail, header pill; S1 (no bounce), S2 folder tab, S4 hide-on-typing.

## Changes
Branch `feat/T-097-chat-declutter`. Built by a Sonnet worker, reviewed and fixed by the lead.

- `src/chats/replyGroups.ts` (new, pure): groups history and live items into user, switch and reply blocks; builds the fold title. Tests in `tests/chats/replyGroups.test.ts` (9).
- `src/ui/ReplyFold.tsx` (new): the one-row fold; open with a live status row while the reply runs, closed when it ends.
- `src/approvals/ApprovalCards.tsx`: decided approvals of the running reply fold into one "Allowed N commands" row inside the fold (`useDecided`, `DecidedGroup`); pending cards unchanged.
- `src/components/ChatView.tsx`: transcript rendered from blocks (`TranscriptBlocks`, `ReplyView`); the message box wrapped in `ChangedFilesDock`; extra bottom padding and a follow-scroll while the bar is up.
- `src/components/ActivityTrail.tsx`: `WorkedLine` removed (the fold header replaces it; the T-056 worked item joins the last reply).
- `src/artifacts/ChatArtifacts.tsx`: `AgentEdits` became `useAgentEdits` (same side effects); new `ChangedFilesDock` with the bar, file list, previews menu, Review, hide button and lip; line counts from the existing diff API; open/closed state per chat in localStorage `hub.changedBar`.
- `src/styles.css`, `brain/design/brand/tokens.json`, `tokens.css`, `DESIGN.md`: S3 motion (clip windows, transform only) and two easing tokens, `ease-exit` and `ease-spring`.
- `brain/design/COMPONENTS.md`: "ReplyFold" entry.

Lead review fixes: the lip now mounts behind the box and rises on the first edit, instead of appearing in place; a chat with no id yet no longer shares its open state with the next new chat (the state moves to the chat's id once it has one); the live thought no longer repeats "Thinking…" under the status row; the transcript follows the bar up when the owner was at the end, so it never covers the last answer.

## Verification
- `npm run typecheck`, `npm run lint`, `npm run format:check`: clean. `npm test`: 66 pass, 0 fail. `npm run build`: built.
- Dev mock (Vite + Playwright): a new chat with edits starts hidden; the lip's transform was sampled per frame: it mounts 34px down behind the box, waits 0.3s, rises with a ~2px spring overshoot and settles at 0. A second new chat started hidden although the first had been opened. Finished reply folds into one "Worked for 14s · Thought 7s · Edited 4 files · …" row; opening it shows the thought; the running reply shows one status row with the live thought. Shots in `shots/T-097/`.
- QA (Haiku worker, `shots/T-097/qa/QA-REPORT.md`): 9 pass, 2 fail, 3 not testable in the mock. Fixed after QA: (1) the bar vanished on a chat switch, because its file list came only from this session's tool steps; the list is now kept per chat (localStorage `hub.agentEdits`, newest 200 chats) and pruned to files git still shows as changed. (2) The lip started ~90ms before the bar was down; its delay is now 0.38s (bar 0.36s). (3) An open file list sat under the message box; the transcript's bottom padding now follows the bar's measured height. (4) The bar said "4 files" while Review showed 6; it now says "4 files edited", with a tooltip that Review shows the whole folder.
- Re-checked in the dev mock after the fixes: back in chat A after switching, the bar is still open with "4 files edited +59 −14"; on hide the bar is down at 383ms and the lip starts at 409ms; with the list open the last row ends at 827px, above the box at 833px.
- Not run: the packaged Tauri app; the multi-item previews menu and the "Allowed N commands" row (the mock has no approvals).
