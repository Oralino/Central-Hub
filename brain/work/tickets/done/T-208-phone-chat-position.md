# T-208: The phone's chat jumps to the top, scrolls sideways and forgets the task list

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-28, **Closed:** 2026-12-28
- **GitHub Issue:** -

## Summary
Reported by the owner from the phone on 2026-12-28:
- After switching tabs (Chats, Jobs and back) the chat stands at its top, not at its newest message.
- The Tasks card opens again after the owner closed it.
- The "8 files" tab above the message box covers the Tasks card.
- The messages can be scrolled left and right.

Found while testing:
- A running reply shows twice after a tab switch.
- File names in a message are drawn 40px tall.

## Cause
The phone rebuilds the chat each time its tab is left, so everything kept only in memory starts over.
- **Position:** the chat went to its end once, when the messages arrived. Parts drawn later made it longer. When a part of the page loads late, the browser itself sets the position to 0, and Central took that for the owner scrolling up.
- **Tasks:** the open state lived in the component and followed "a reply is running".
- **Files tab:** it was drawn over whatever is above the message box. This was so on the desktop too.
- **Sideways:** the "Switched to ..." line could not wrap, so with its "View handoff" button it was up to 103px wider than the screen.
- **Shown twice:** the live copy of a turn is cut from the saved history when the texts match. Two texts in a row are joined with other line breaks in the history, so they did not match.
- **Tall file names:** the phone's 40px minimum height for buttons also applied to file names inside a sentence.

## Decision
- The chat follows its end whenever its content or its box changes size, until the owner scrolls up. Only a scroll right after a touch, wheel, key or click in the chat counts as the owner's. Growth within a second of a click in the messages is something they opened, so it isn't followed.
- The owner's choice for the Tasks card is kept per chat, also across a restart. Until they make one, it opens while a reply runs.
- When something sits above the message box, the files tab and bar get their own room under it. Otherwise they still float over the messages.
- Texts are matched without their spacing, and two texts in a row are drawn as one message.
- Rejected: keeping the chat alive in the background while another tab shows. It would keep drawing a streaming reply nobody sees.

## Changes
Branch `feat/T-207-messages-stay-put`, together with T-207, PR [#179](https://github.com/Oralino/Central-Hub/pull/179), merged as `6fc0121`. Commits: `65f9831`, `9604d0c`.
- `useFollowEnd.ts`, `ChatTasks.tsx`, `src/chats/tasksOpen.ts` (new), `ChatArtifacts.tsx` (`below`), `ChatTranscript.tsx`, `liveTranscript.ts`, `replyGroups.ts`, `PathChip.tsx`.
- `onToggle` and `onToggleWork` are gone: the chat sees every click in the messages itself.

## Verification
The real phone app at 390 x 844 in headless Chrome, with the dev app's own data and live replies. Its calls went through a test bridge to the dev app, because the installed Central holds the phone port. The phone server itself was not part of the test and did not change.
- **Position:** a hidden and re-shown message list left the released code at 0 of 2241 and the new code at the end. Opening and re-opening six long real chats, and nine tab switches during a running reply, always ended at the newest message. Scrolling up by finger stays, and "Jump to latest" goes back.
- **Tasks and files:** in a live Antigravity reply with five tasks and an edited file, the closed card stayed closed through two tab switches, and the tab and the open bar sat under it. The same on the desktop.
- **Sideways:** 17 real chats of all four kinds, three of them with the line that caused it: none is wider than the screen.
- **Shown twice:** the released code showed two copies in the same reply where the new code showed one.
- **Review** by Gemini Hydrogen: two timing gaps in `useFollowEnd.ts` (after "Jump to latest", and when switching chats right after scrolling), both fixed and agreed on the recheck. It found the saved positions of switched threads unchanged and nothing in the QA searches.
- Checks: 248 frontend tests, 1223 Rust tests, typecheck, build, ESLint, Prettier, `cargo fmt --check`, clippy.
- Seen, not changed: opening a chat asks Strata for its models each time (about 3 seconds in the dev app), and the phone's other calls wait behind it.
- Not tested: a real phone, the light theme.
