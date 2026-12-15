# T-114: Codex plan usage in the Usage tab and chat chip

- **Type:** feature
- **Status:** in progress
- **Opened:** 2026-12-15 Â· **Closed:** -
- **GitHub Issue:** -

## Summary
Show the Codex plan's 5-hour and weekly windows: a "Codex plan" tile in the Usage summary, and the chat usage chip (and fallback picker) following a Codex chat.

## Decision
- `planTile()` in `src/usage/UsageView.tsx` replaces the Claude-only tile code, so both plan tiles share one rule (no data, signed out, available, warn at 20% or less).
- The summary grid is 2 columns, 4 from `lg`, 5 from `2xl`. A first try (3 columns at `md`) truncated "Total tokens" at about 800 px and was dropped.
- No new component or token; the tile is the existing `StatCard`. Mockup: the rendered mock-data screens below stand in for a separate mockup (the layout is one more tile in an existing row).

## Changes
`src/chats/quotaHelper.ts`, `src/components/UsageDialButton.tsx`, `src/usage/UsageView.tsx`, `src/usage/devMock.ts`. Branch `hub/job-1797313197-1-task-5`. Frontend only: this branch has no Rust Codex quota reader, so the live app returns no Codex quota.

## Verification
Run 2026-12-15:
- Dev app over the debug port (`npm run dev:debug`, real data): Usage tab shows Claude Code "79% left", and "Codex plan: â€”, No quota data" (the no-data case). No console errors from the change. Screenshot: `brain/design/evidence/T-114-usage-live-empty.png`.
- Browser mock (`npm run dev`, mock quotas) in Edge: Codex tile "74% left Â· 5-hour window Â· 38% weekly"; the Account quotas list shows the Codex card. At 1478 px: 4 columns; at 798 px: 2 columns, no truncation. Screenshots: `brain/design/evidence/T-114-usage-mock-wide.png`, `T-114-usage-mock-narrow.png`.
- Code review (code-reviewer): fixed the Codex card label (now 'Plan', re-checked in the mock) and the raw reset timestamp in the tile subtitle. Not changed: the 5th tile wrapping to a second row at 2-4 columns (accepted), the pools[0] choice (same as the Claude tile), and the weekly-only wording (copied from the existing Claude tile).
- `npm run typecheck`, `lint`, `format:check`: pass.
- Not tested: a live Codex quota (no backend reader in this branch), the chat chip with a real Codex chat, light theme, the signed-out state for Codex.

### UI checklist
- [x] Matches the mockup / DESIGN.md (rendered screens above; one extra StatCard)
- [x] Only `src/ui/` components (existing StatCard)
- [x] Only tokens
- [x] Blue only for running/live/focus; warning colour comes with text
- [x] Providers: no logo added
- [x] Icons: none added
- [x] Mono/serif unchanged
- [x] One primary button per region: unchanged
- [x] Copy: sentence case, units shown ("% left")
- [x] Keyboard: tiles are non-interactive, unchanged
- [x] Contrast unchanged; dark theme only checked
- [x] Empty state handled (live app); loading/error use the existing summary states
- [x] No secrets rendered
- [x] `npm run typecheck` passes
- [x] Screenshots attached

