# T-145: Fold Home's Activity sections

- **Type:** change
- **Status:** done
- **Opened:** 2026-12-22 · **Closed:** 2026-12-22
- **GitHub Issue:** -

## Summary
The owner wants the sections in Home's Activity panel (Plans, Live job, the team) to be collapsible (2026-12-22).

## Decision
- The existing collapsible `SectionHeader` (T-106), so it works like the Extensions tab. Open by default, and each choice is remembered on this PC.
- A folded section keeps a short summary in its header. Plans shows the highest share used, with the alert icon and colour from 75%, so folding never hides a plan that is about to run out.
- An open chat's Activity rows already fold (`LedgerRow`), so they are unchanged.

## Changes
- `src/home/HomeSidePanel.tsx` (`FoldSection`), `brain/design/DESIGN.md`.
- **Branch:** `feat/T-143-home-plan-usage`, PR https://github.com/Oralino/Central-Hub/pull/134 (with T-143)

## Verification
- **Checks:** typecheck, lint, format check, build and `npm test` (118 pass).
- **Dev app with real data:** each section folds and opens by mouse, Plans also by keyboard (Enter); the choice survives a reload; the folded summaries are right.
- **Browser version with made-up quotas:** a plan at 92% shows "Highest 92% used" in red with the alert icon while folded.
- **Review** (Gemini Hydrogen through Central): three findings. Fixed: "1 agents"; a blank folded header when the first reading fails. Not changed: a very long team name can squeeze the header, as before (the shared `SectionHeader`).
- **Not tested:** the installed release build.

## Closed
Merged in [PR 134](https://github.com/Oralino/Central-Hub/pull/134). Commits:
- `13c2e5e` feat: fold Home's Activity sections (T-145)
