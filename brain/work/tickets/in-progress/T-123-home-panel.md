# T-123: Home side panel: plans, this computer, live job, running now

- **Type:** change
- **Status:** in progress
- **Opened:** 2026-12-15 · **Closed:** -
- **GitHub Issue:** -

## Summary
The owner disliked T-122's Home panel. They asked for a panel that works for any mix of providers and shows only what is connected. They also asked to combine the 5-hour and weekly limits, to repeat nothing the Home page already shows, to bring back the v0.1.4 live job card and to make the mascots bigger. Mockups: `brain/design/mockups/home-panel-v2.html`. The owner chose option A with the "two lines" meter and This computer under Plans (2026-12-15).

## Decision
- **Plans:** one block per signed-in plan, built from `get_provider_quotas` with status "available". Each shows its logo and name, "N% left" for the window closer to running out, and one thin line per window it reports (5h, week, or month on Codex free) with reset times. Claude Code comes first. Antigravity on the owner's tier reports only a weekly window (checked with `agy usage --json`: one "Gemini Models" group, weekly bucket only), so it shows one line. Readings reload every 5 minutes; a failed reload keeps the last good one.
- **This computer:** only when Ollama or Strata has models. It lists the models in memory (new read-only command `ollama_loaded_models`, plus `strata_runs`), with Unload where the hub may unload. Unload is disabled while a chat or job works, since they may use the model. Graphics memory and RAM come from `system_memory`.
- **Used, not left (owner, 2026-12-15, after install):** every plan shows how much is used, like the composer chip, instead of how much is left. The bars fill up; amber from 75% used, red from 90%. Checked with real data: Claude Code 49% / 20% used, matching the chip exactly; Antigravity 22%; Codex 1% / 2%.
- **Live job:** the v0.1.4 card, restored as the owner asked.
- **Running now:** every chat with a reply running or background tasks left (new `useActiveChatKeys`). Each row has its mascot, what it is doing and a timer, and opens the chat.
- **Left out because Home already shows them:** tokens today, API spend, tasks merged, recent chats, the jobs count in the greeting, and the Needs you and Jobs counts in the sidebar.
- **Mascots:** sprites now draw at 0.66 of their size instead of 0.5, everywhere. The taller llama draws at 0.6 so its feet stay inside the circle.
- **Branch:** `feat/T-123-home-panel`, made on top of `feat/T-122-activity-panel-redesign` because it reuses T-122's `toProvider` quota fix. Its PR shows only T-123 once T-122 is merged.

## Changes
- `src/home/HomeSidePanel.tsx` (rewritten), `src/App.tsx` (`onOpenChat`).
- `src/chats/liveRuns.ts` (`useActiveChatKeys`).
- `src-tauri/src/system.rs` and `lib.rs` (`ollama_loaded_models`), `src/system/api.ts`, `src/system/devMock.ts`.
- `src/ui/Mascot.tsx` (sprite scale).
- Docs: DESIGN.md (Home), mockup `home-panel-v2.html`.

## Verification
- **Checks:** typecheck, lint, format check, build, `npm test` (79 pass), `cargo fmt --check`, clippy with `-D warnings`, `cargo test` (871 pass). One orchestrator review test failed once and passed when run alone. It is unrelated to this change and flaky.
- **Real usage, dev app with the owner's data, compared with the sources:**
  - Plans showed Claude Code 59% / 80% left, Antigravity 78% (week only) and Codex 99% / 98%, matching `get_provider_quotas` value for value, with the right reset times.
  - Claude's figures match the composer chip ("41% used, 20% used"). The reading was taken 0 minutes earlier.
  - Antigravity's 78% matches `agy usage`.
  - Each bar's width equals its percentage.
  - This computer is hidden: no Ollama or Strata models are installed on this PC (`list_models`).
- **Browser mock:**
  - Four plans, with Antigravity's two pools named.
  - Free-text reset words from a reader are cleaned or dropped. That was a bug found in testing; it is fixed.
  - This computer's memory matches the mock readings.
  - The live job card shows.
  - A chat leaving background work shows in Running now ("Working… 6s", then "Background, 2 left running").
  - Bigger mascots in the team list.
- **QA:** all checks passed (the flaky test noted above).
- **Review:** 8 findings.
  - Fixed: quotas never reloading; Unload possible while a chat or job works; a second Unload during a first; the llama clipping; loose date parsing and a truncated reset line; Ollama models flickering after a failed read.
  - Not changed: a chat not yet in the index shows "A new chat" and is not clickable until the index has it; ThisComputerCard and the Home section both handle Unload (merging them is follow-up work).
- **Not tested:** Unload of a real loaded model (none on this PC; the mock path only), Codex free's monthly window with real data, the light theme.
