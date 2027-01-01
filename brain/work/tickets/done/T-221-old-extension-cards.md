# T-221: Old extension cards show in other chats while a message is sent

- **Type:** bug
- **Status:** done
- **Opened:** 2027-01-01, **Closed:** 2027-01-01
- **GitHub Issue:** -

## Summary
The same extension suggestions kept appearing in chats that never asked for one, even with "Let agents suggest extensions" off, and then disappeared.

## Cause
No agent suggested anything: these were saved cards from older chats, here the test chats of [T-211](T-211-find-extensions.md) and [T-212](T-212-discover-extensions.md).
- At launch, `Suggestions::new` empties the run id of every saved card, because run ids start again.
- A reply being sent has an empty run id too, until the backend answers with the real one (`liveRuns.ts`).
- `Suggestions::of` compared the two, so every old card matched until the real run id arrived. Showing saved cards doesn't depend on the switch, which only stops new suggestions.

Why T-211 and T-212 missed it: it needs saved cards, a restart, and then a message in a different chat. The dev-app tests looked at the chats that had asked for an extension. The unit test for a restart tried the run ids `r1` and `r2`, never an empty one. The reviewers read the diff only, as `CLAUDE.md` asks.

## Decision
- `Suggestions::of` treats an empty run id as no run. This is the fix, and covers the phone too.
- `useChatSuggestions` does the same, and drops an answer that arrives after the chat or run changed.
- Cards stay in the chat they were made in when the switch is off: they are part of its history.

## Changes
Branch `fix/T-221-old-extension-cards`, PR [#191](https://github.com/Oralino/Central-Hub/pull/191), merged as `dc7b215`. Commit: `0167074`. Files: `src-tauri/src/extensions/suggest.rs`, `suggest_tests.rs`, `src/extensions/SuggestionCard.tsx`.

Phone: same commands and chat view, nothing separate to change.

## Verification
- The restart unit test, with an empty run id added, failed before the fix and passes after.
- Dev app through the debug port, one Claude Code chat (Sonnet, Low) in `central-scratch`, with the switch off. Every card that appeared was recorded while a message was sent. Old code: 16 saved cards returned for an empty run id, and 5 "Review and add" cards appeared and vanished. Fixed code: none, in two runs.
- Two archived chats that had asked for an extension still show their own card.
- Checks: `cargo fmt --check`, clippy, `cargo test` (1294), `npm run lint`, `format:check`, `npm test`, `npm run build`: all pass.
- Review and QA of the diff by Gemini Hydrogen: no findings.
- Not tested in the app: the first message of a brand-new chat, Codex and Antigravity chats (only the lookup was called for them), a new suggestion made live, the phone. No look was changed, so no light theme or narrow window test.
