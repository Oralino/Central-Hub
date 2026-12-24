# T-157: A calmer Usage tab

- **Type:** change
- **Status:** done
- **Opened:** 2026-12-24, **Closed:** 2026-12-24 (PR #149)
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
- **Big windows** (the owner uses 21:9): still one column, up to 1600px wide instead of 1120px, and the bar chart takes the spare height up to 440px (`useSpareHeight.ts`). Rejected by the owner after mockups: filling the space with Memory, both charts and longer lists (too bloated), and limits beside tokens.
- **No middle dots** in the text of Usage and Home (owner rule, now in UI-RULES.md and checked by ESLint for those folders); the rest of the app is T-158.
- The pace is the average rate over the window so far, shown only with a real reset time and once a tenth of the window has passed.

## Changes
- Core: `get_usage_series` takes `by` (provider, model, chat) and returns groups plus points (`usage/ledger.rs`, `model.rs`, `mod.rs`); `usage/names.rs` resolves chat titles, threads, jobs and subagents; `Subagents::chat_parents`.
- UI: `usage/UsageView.tsx` split into `PlanLimits.tsx`, `TokensSection.tsx` and `MemorySection.tsx`; logic in `pace.ts`, `breakdown.ts` and `series.ts`. New `src/ui/`: `HighlightBars` (replaces `TokenBars`), `PaceBar`, `ExpandRow`, `ShareRow`. Home's Plans box uses the same `pace.ts`.
- Branch `feat/T-157-usage-redesign`, commits `77ac75c` (core), `d07f45d` (UI), `2d7106d` (wider column), `6915e38` (middle dots). Screenshots with sample data: [overview](T-157-img/overview.png), [21:9 with a row picked](T-157-img/overview-21x9.png), [light](T-157-img/light.png), [memory](T-157-img/memory.png).

## Verification
- **Checks:** `cargo fmt --check`, clippy with `-D warnings`, `cargo test` (1,115 passed, 14 ignored); typecheck, lint, format check, build, `npm test` (157 passed, 9 of them new).
- **Dev app through the debug port, real data, 1280 x 800, charcoal theme and light:** for every period and grouping (12) the series adds up to the summary's tokens and cost; by chat takes about 0.3 s, the others under 20 ms. Driven: all periods, quick period switching, grouping, picking and clearing a row, Time of day, opening a plan row with Enter, Show its tokens, Memory with the last hour, Home's Plans box. The page needs no scrolling at that size.
- **Browser mock (headless Edge):** 960px wide, a failed load of a period and of a grouping, a full window, worded resets, signed-out plans, no plans.
- **Review (GPT-6-Luna through Central):** two findings, both fixed: a failed period load left the old numbers under the new period's name, and IMPLEMENTATION.md still named TokenBars. The follow-up found nothing.
- **Not tested:** Check now (it spends plan tokens), Warm dark, a packaged build, a history over 60 days (unit test only).
- **Wider column (after the first review):** dev app at the owner's 21:9 window (2752 x 1130) with real data: page 1600px, chart 440px, no scrolling; Show more doesn't resize the chart, opening a plan row shrinks it so the page still fits. Browser mock, resized live through nine sizes from 960 x 700 to 3840 x 1080: stable heights, no console errors; scrolls 27px at 1366 x 768 and more at 960 x 700. Checks re-run (UI only) and the reviewer's follow-up found nothing.
