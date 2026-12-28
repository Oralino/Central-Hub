# T-191: The handoff text shows in the chat after a switch in Plan mode

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-27, **Closed:** 2026-12-28
- **GitHub Issue:** -

## Summary
Switching a chat to Antigravity in Plan mode shows the hidden context in the owner's message: `/plan <!-- hub-handoff --> User: ... <!-- /hub-handoff -->`. Seen on the desktop and the phone while testing PR #168, with Claude Haiku to Gemini Neon.

## Cause
Confirmed in saved chats: in Plan mode Antigravity itself saves the message as `/plan` followed by the hidden block, and `strip_seeded_prompt` removed the block only at the very start of a message.

## Decision
A `/plan` right before the hidden block is removed together with it. A message that starts with `/plan` and has no hidden block stays as typed. Old chats are right too, as the text is cleaned when it is read.

## Changes
Branch `fix/T-137-open-tickets`, PR #177 (`ce71a69`).
- `src-tauri/src/chats/handoff.rs` (`strip_seeded_prompt` and its test).

## Verification
- Automated tests: `cargo test` (1216 passed, including `strip_seeded_prompt` tests for `/plan <!-- hub-handoff -->...<!-- /hub-handoff -->` and plain `/plan ...` messages), `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`.
- Dev app (`npm run dev:debug` + `cdp.mjs`): switched a live Codex scratch chat (`t137-verify-scratch`) to Antigravity (`gemini-4-carbon`) in Plan mode (`mode: "plan"`, `carry: "handoff"`). Confirmed the raw Antigravity transcript on disk starts with `/plan <!-- hub-handoff -->`, while `load_transcript` and the rendered chat UI (verified by DOM check and screenshot) show only the typed message (`"Reply with ONLY the word READY"`) with zero handoff text leaked. Also checked 5 existing Antigravity chats (0 leaks).
- Independent review (`codex-qa-2` on Gemini Hydrogen): no findings; QA searches clean.
