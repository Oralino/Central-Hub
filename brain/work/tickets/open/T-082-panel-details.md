# T-082: Activity and side panel details (folded into the tickets that own them)

- **Type:** change
- **Status:** folded: each item ships inside the pull request that introduces the thing it touches, so none waits on another ticket
- **Opened:** 2026-12-12 · **Closed:** -
- **GitHub Issue:** -

## Summary
Small changes made while using the panels. Each one belongs to a feature that has its own pull request, so it goes there instead of in a separate pull request that would depend on them all.

## Where each item went
- **Context card, closed and open** (closed: the share and one neutral bar that turns warning at 75% and danger at 90%; open: the coloured split, the legend, the parts list with shares, the cache note, the plan limits, the actions behind a divider): T-080.
- **Pointer cursor on pressable lines:** in each pull request, for the rows it adds (T-080 for the existing rows).
- **Plan:** the bar is warning-coloured while under way and success-coloured when done (`Meter` gets a `progress` option); each step's marker has a hover hint (Done, In progress, Not marked done, Not started yet); a step left "in progress" while nothing runs shows as an unfinished box, not a spinner: T-083.
- **Background tasks card** on the neutral raised surface, not blue (blue stays for "running"): T-073.
- **Team agents** open their live log in a tab (from the job's log, `jobs/logStore.ts`): T-084.
- **Side panel:** the `+` button sits level with the panel switch when no tab is open and level with the tabs otherwise; the panel stays mounted but hidden when closed so pages keep running: T-077.
