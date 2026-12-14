# T-042: Usage charts (token bars, heatmap) and the Tooltip component

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-11 · **Closed:** 2026-12-12
- **GitHub Issue:** -

## Summary
The Telemetry redesign (T-021) left three pieces of DESIGN.md v2 unbuilt: the Tooltip, the TokenBars chart and the activity Heatmap. The Usage screen showed only totals, with no view of tokens over time or of when the agents work. This ticket builds the three components from their COMPONENTS.md specs and adds them to Usage as in mockup `06-usage`.

## Decision
- **Data:** a new command `get_usage_series(period, todayStartMs)` returns input and output tokens per 15-minute bucket from the existing SQLite ledger (`UsageLedger::series`). The UI (`src/usage/series.ts`) groups the buckets into local hours, days or weeks and a weekday x hour grid. 15 minutes keeps half- and quarter-hour time zones exact without the core needing to know the time zone.
- **Local "Today":** "Today" used to start at UTC midnight, so for the owner (UTC-5) it began at 19:00 the day before. Both usage commands now take `todayStartMs` (local midnight from the UI); the core ignores a value in the future or over a day old and falls back to UTC midnight. This also fixes Home's "today" totals.
- **TokenBars:** input above the baseline in `chart-input`, output below in `accent`, each half on its own scale (input is often 100x output), both maxima on the axis. Columns are tab stops with a spoken label. Today: by hour; 7 and 30 days: by day; All: by day up to 60 days, then by week.
- **Heatmap:** input plus output tokens by weekday (Monday first) and local hour, five steps of the `heat-*` ramp by quarters of the busiest cell. Cells aren't tab stops (168 would bury the page); the busiest hour is stated in text below.
- **Tooltip:** portal, above the trigger with a flip, 400 ms hover delay (60 ms on charts), at once on keyboard focus, Esc and scroll close it, `aria-describedby` while open. `Button` now shows its hint in a Tooltip instead of the native `title` (`tooltip`, else `title`, else an icon-only button's `aria-label`), so every icon-only button names itself without touching the screens.
- **Also:** `formatTokens` gains billions ("1.20B"); the Total tokens tile carries a Sparkline of the bars.
- **Rejected:** a heat value of "agent runs" as in the mockup's caption: the ledger records usage deltas, not runs, so tokens are the honest measure. Hourly buckets from the core: wrong by 30 or 45 minutes in some time zones.

## Changes
Branch `claude/project-thread-tovq0o`, PR #22. Renumbered from T-041 after another T-041 (Load switch, PR #23) merged first; the first four commits still say T-041.
- Core: `src-tauri/src/usage/ledger.rs` (`series`, `summarize_since`, public `period_start_ms` with the local day start), `usage/model.rs` (`UsageBucket`), `usage/mod.rs` (`get_usage_series`, `todayStartMs` on `get_usage_summary`, `SERIES_BUCKET_MS`), `usage/tests.rs`, `lib.rs`.
- UI: `src/ui/Tooltip.tsx`, `TokenBars.tsx`, `Heatmap.tsx` (new), `src/ui/Button.tsx`, `src/ui/index.ts`, `src/usage/series.ts` (new), `src/usage/UsageView.tsx`, `src/usage/api.ts`, `src/usage/devMock.ts`, `src/lib/format.ts`.
- Docs: `brain/design/COMPONENTS.md` (Button, Tooltip, TokenBars, Heatmap), `brain/design/DESIGN.md` (Usage), `brain/engineering/ARCHITECTURE.md`.
- Screenshots: `brain/work/tickets/shots/T-042/` (dev UI with mock data).

## Verification
- `cargo test usage::`: 20 passed, including `series_sums_tokens_per_bucket_oldest_first` and `today_starts_at_local_midnight_when_the_ui_sends_it`. `cargo fmt --check` clean.
- `npm run typecheck`, `npm run lint`, `npm run format:check` clean.
- Dev UI (mock data, dark and light): Today, 7 days, 30 days and All render; column and cell tooltips show the right values; the sidebar's icon-only buttons show their Tooltip; no console errors.
- To check on Windows: CI (clippy and the full `cargo test`), and the real app's Usage screen with the owner's own history.
