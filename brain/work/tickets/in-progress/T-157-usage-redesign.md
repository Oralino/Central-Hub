# T-157: A calmer Usage tab

- **Type:** change
- **Status:** in progress
- **Opened:** 2026-12-24 · **Closed:** -
- **GitHub Issue:** -

## Summary
The Usage tab had grown to about 2,025px at a 1280px window: plan limits twice (tiles, then cards far below), the period picker above limits and memory it doesn't affect, and "% left" where Home and the composer say "% used". The owner asked for a redesign based on what people like in such screens.

## Decision
Mockup `brain/design/mockups/usage-redesign.html` (today's tab: `usage-redesign-current.png`), approved by the owner 2026-12-24.
- **Answer first:** one sentence names the plan closest to its limit and whether it lasts until the reset. Users of Codex asked for the reset time and such a forecast in the main view.
- **One row per plan** instead of tiles plus cards, both windows side by side, a mark for the time passed, always "used". Each limit stays separate: a combined percentage hid exhausted limits from Cursor's users. Rows open to the pace in words, Check now (Claude Code) and Show its tokens.
- **One chart, one list.** Time and time of day share a slot. Bars are grey; the picked provider, model or chat takes its provider's colour. Rejected: stacking every provider's colour (up to seven, two of them the same). Input and output moved from the chart to the totals line and the tooltip.
- **Memory is its own view** in the tab, since it is about this PC, not plans or a period.
- **A chat's row counts its subagents and every model it switched to**, as "Whole chat" does. Deleted chats and tokens outside a chat share one row.
- The pace is the average rate over the window so far, shown only with a real reset time and once a tenth of the window has passed.

## Changes
- Core: `get_usage_series` takes `by` (provider, model, chat) and returns groups plus points (`usage/ledger.rs`, `model.rs`, `mod.rs`); `usage/names.rs` resolves chat titles, threads, jobs and subagents; `Subagents::chat_parents`.
- UI: `usage/UsageView.tsx` split into `PlanLimits.tsx`, `TokensSection.tsx` and `MemorySection.tsx`; logic in `pace.ts`, `breakdown.ts` and `series.ts`. New `src/ui/`: `HighlightBars` (replaces `TokenBars`), `PaceBar`, `ExpandRow`, `ShareRow`. Home's Plans box uses the same `pace.ts`.
- Branch `feat/T-157-usage-redesign`.

## Verification
- **Checks:** `cargo fmt --check`, clippy with `-D warnings`, `cargo test` (1,115 passed, 14 ignored); typecheck, lint, format check, build, `npm test` (157 passed, 9 of them new).
- **Dev app through the debug port, real data, 1280 x 800, charcoal theme and light:** for every period and grouping (12) the series adds up to the summary's tokens and cost; by chat takes about 0.3 s, the others under 20 ms. Driven: all periods, quick period switching, grouping, picking and clearing a row, Time of day, opening a plan row with Enter, Show its tokens, Memory with the last hour, Home's Plans box. The page needs no scrolling at that size.
- **Browser mock (headless Edge):** 960px wide, a failed load of a period and of a grouping, a full window, worded resets, signed-out plans, no plans.
- **Review (GPT-6-Luna through Central):** two findings, both fixed: a failed period load left the old numbers under the new period's name, and IMPLEMENTATION.md still named TokenBars. The follow-up found nothing.
- **Not tested:** Check now (it spends plan tokens), Warm dark, a packaged build, a history over 60 days (unit test only).
