# T-102: Usage chip follows the picked model, and Claude Code usage loads at launch

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-14 · **Closed:** 2026-12-14
- **GitHub Issue:** -

## Summary
The usage chip in the chat box (5h and weekly, T-089) only ever showed Claude Code's plan, whatever model was picked. It should show the pool of the picked model: Claude Code, Antigravity Gemini, or Antigravity Claude / GPT. Local and API models have no plan, so no chip. Claude Code's chip was also missing after every app start until a Claude chat got a reply.

## Cause
- `UsageDialButton` read Claude Code's pool directly instead of the pool for the picked tool and model.
- Claude Code's reading was kept only in memory (`CLAUDE_READING`), so a fresh launch had none until a reply carried a `rate_limit_event`.

## Decision
- `poolForTarget` (`chats/quotaHelper.ts`) returns the pool and its name for a tool, model and source; `quotaForTarget` now builds on it. The chip gets the tool, model and source of the new-chat pick, a pending model switch, or the open chat, and is hidden when the source is local or API.
- The last Claude Code reading is saved to `claude_quota.json` in the app data folder (percentages and reset times only) and loaded at startup; a window that reset since then shows as full.
- At launch a background probe (one tiny request, a few plan tokens, the same as "Check now") takes a fresh reading and emits `claude-quota-updated`, which the chat view listens for. Skipped when the saved reading is under 5 minutes old. Every Claude Code reply refreshes the reading for free, as before.
- Rejected: probing on every chat open (spends tokens for no gain).

## Changes
`src/chats/quotaHelper.ts`, `src/components/UsageDialButton.tsx`, `src/components/ChatView.tsx`, `src/usage/api.ts`, `src-tauri/src/usage/quota.rs`, `src-tauri/src/lib.rs`. Branch `fix/T-102-usage-chip-per-provider`. PR #96. Also in this branch: 17 finished tickets (merged PRs) moved to `done/`, with `TASKS.md` and `DONE.md` updated.

## Verification
Dev app with the debug port: Gemini model shows "Gemini usage", Antigravity Claude shows "Claude / GPT usage", an Ollama model shows no chip, and the Claude Code reading is there right after launch. Owner confirmed the chip. `npm run lint`, `typecheck`, `format:check`; `cargo fmt --check`, `clippy -D warnings`, `cargo test usage`.
