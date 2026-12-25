# T-143: Each plan's usage on Home

- **Type:** change
- **Status:** done
- **Opened:** 2026-12-22 · **Closed:** 2026-12-22
- **GitHub Issue:** -

## Summary
Home's right panel showed at most three quota rings, so some plans and windows were missing. It should show every connected plan with each of its limits.

## Decision
- The owner tried PRs 115 (Activity panel redesign) and 116 (Home side panel) together on `main` and kept only the Plans section of PR 116 (2026-12-22).
- Left out, so `main` stays as it was: the Activity panel redesign, This computer and Running now on Home, the bigger mascots, `StatTile` and the `ollama_loaded_models` command.
- Plans: one block per signed-in plan, Claude Code first, with its logo, the share used in the window closest to its limit, one line per window and the reset times. It reloads every 5 minutes, and a failed reload keeps the last good reading.
- `QuotaRing` is no longer used on Home. It stays in `src/ui/` as a catalogued component.

## Changes
- `src/home/HomeSidePanel.tsx`: the Plans section, taken from PR 116, replaces the quota rings; far-off resets show a date.
- Docs: `DESIGN.md` (Home's plans).
- **Branch:** `feat/T-143-home-plan-usage`, PR https://github.com/Oralino/Central-Hub/pull/134

## Verification
- **Checks:** typecheck, lint, format check and `npm test` (118 pass).
- **Dev app with real data (dark theme):** Home shows four plans; every percentage, bar width and reset time matches `get_provider_quotas`, and Claude Code's match the composer chip. A chat's Activity panel is `main`'s again.
- **Fixed while testing:** Codex's monthly reset (Jan 13) showed as "Wed 6:57 PM"; a reset a week or more away now shows its date.
- **Browser mock with made-up quotas:** loading, failed and signed-out (hidden) states; 76% shows amber and 92% red, each with the alert icon; light theme; a 1100px window, where the panel opens over the chat at 297px without overflow.
- **Review** (Gemini Hydrogen through Central): five findings, all fixed: the alert icon beside amber and red, the colour now follows the rounded number, Claude Code's first reading shows as soon as it lands, the provider isn't read out twice, DESIGN.md.
- **Not tested:** the installed release build.

## Closed
Merged in [PR 134](https://github.com/Oralino/Central-Hub/pull/134). Commits:
- `49a75db` feat: show every connected plan's usage on Home (T-143)
