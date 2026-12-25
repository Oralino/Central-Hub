# T-156: Finished subagents pile up in the Team box

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-23 · **Closed:** 2026-12-23
- **GitHub Issue:** -

## Summary
Overview's Team box gets one more row for every subagent the chat starts and never folds the finished ones (owner). Thirteen rows were the work of four members.

## Cause
`SubagentList` draws one row per subagent id. Every start has its own id, a follow-up to a finished reviewer (`continue_from`) included, and `useChatSubagents` adds every earlier one from the saved logs, so the list only grows. The rows also don't say what each run was for, so repeats look identical.

## Decision
One row per member with its latest state, number of runs, failures and total tokens; a click opens its runs, newest first, each with its title. A working member moves to the top and shows its running task by itself ([mockup](../../../design/mockups/team-list-proposal.png), owner approved 2026-12-23). A member with one run opens it at once. The CLI's own subagents group by type. The role left the row, as in the mockup; it is in the run's tab.

Rejected: removing finished subagents from the list (their conversations are reopened from it, T-142); one "13 finished" line (short, but opening it brings the same pile back).

## Changes
[PR 146](https://github.com/Oralino/Central-Hub/pull/146), commit `2fe6cb5` (fix: show one row per member in the Team box instead of one per run). [Screenshot](T-156-img/team-box.png), sample data.

Branch `fix/T-156-team-list-one-row-per-member`: `src/chats/memberRuns.ts` (grouping), `SubagentList.tsx`, `ChatTeamSection.tsx`, `tests/chats/memberRuns.test.ts`, `DESIGN.md`. No Rust change.

## Verification
- typecheck, lint, format check, `npm test` (148): pass.
- Dev app, the owner's saved chat with 13 runs: 4 rows with the right counts and token totals. Opened and closed by click and by Enter; a run and a single-run member each opened their tab; accessible names and `aria-expanded` read correctly.
- Browser mock: four subagents working at once came first with their step and time, one of them with earlier runs, and folded when they ended; failed, stopped, waiting to merge, a very long name; light theme with finished rows.
- Review (Codex Reviewer, Roster), before the list was moved 8px to line up with the budget bar: no bugs. It noted the missing role (kept, see Decision), `duration-[120ms]` (used across `src/ui/`, kept) and this ticket's old status (fixed).
- Not run: a live subagent in the dev app, a screen reader, cargo checks (no Rust change).

## Closed
Merged in [PR 146](https://github.com/Oralino/Central-Hub/pull/146). Commits:
- `2fe6cb5` fix: show one row per member in the Team box instead of one per run (T-156)
