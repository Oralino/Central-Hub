# T-185: Load older messages in a chat

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-26 · **Closed:** 2026-12-26
- **GitHub Issue:** -

## Summary
A long chat showed "Older messages aren't shown." at the top, with no way to see them.

## Cause
The readers keep only the newest 300 messages (400 for Central's own and switched-model chats). Tool steps and thoughts count as messages, so agent chats reach the limit quickly. Nothing is lost from the chat's file.

## Decision
A "Load older messages" button between two lines (the owner picked mockup B, [T-185-load-older.png](../../../design/mockups/T-185-load-older.png)). Each click reads 300 more messages and keeps the view where it was. The view remembers where it starts (`from`), so a reload after a reply never drops messages already shown. Finished replies and the owner's messages are memoised: the whole transcript was redrawn for every chunk of a streaming reply, which loading older messages made worse. Rejected: not counting tool steps, or a higher limit, which only move the cut.

## Changes
`load_transcript` takes `from` and returns `hidden` (`chats/mod.rs`, the four readers), `ChatView.tsx`, `replyGroups.ts` (keys stay with their blocks), branch `fix/T-185-load-older`, PR #165.

## Verification
- Checks: typecheck, lint, Prettier, `cargo fmt --check`, clippy with warnings as errors, `cargo test` (1130 passed, 14 ignored).
- Dev app over the debug port, real chats opened read-only: `load_transcript` gave 300, 600 and all 884 messages for one chat, and 400, 800 and all 1842 for a switched-model one. A real click on a 453-message chat added 2,808 px above; the tracked message moved under 0.5 px and the button went away. An opened fold stayed open.
Second round (the count-based window above replaced, then tested):
- Checks again: typecheck, lint, Prettier, build, `cargo fmt --check`, clippy, `cargo test` (1130 passed).
- Dev app: a Central chat (900 messages), a Codex scratch chat (lengthened by hand, real GPT-6-Luna replies) and a real Antigravity chat (read-only) all load back to the start. Clicking during a reply works, and the first shown message stays after the reply. A failed load (file moved away) shows its error under the button and the retry works. Light theme and a 760 px window look right.
- Pauses during a reply with 300 replies shown: about 150 s of long tasks in a 75 s window before memoising, 0.1 s after.
- Switching models with older messages loaded (Codex to Gemini Neon, one scratch chat): the first shown message and the loaded ones stayed.
- Review follow-up: two findings, neither holds (`hidden` is the real start of what is returned; the busy button takes no second click).
- Test chats archived.
- Rebased on `main` after the code cleanup split `ChatView.tsx` (the memoised components are now in `chat/ChatTranscript.tsx`). Checks passed again (`cargo test` 1145 passed); the button was re-tested in one Central chat: 200 to 350 messages, position held. Screenshot: [T-185-load-older.png](../../../design/evidence/T-185-load-older.png).
