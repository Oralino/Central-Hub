# T-082: Activity and side panel details

- **Type:** change
- **Status:** open
- **Opened:** 2026-12-12 · **Closed:** -
- **GitHub Issue:** -
- **Relates to:** T-072 (rows), T-077 (side panel), T-080 (look). Each item stands alone and can be taken or dropped.

## Summary
Small changes to the Activity and side panels that were made while using them, collected so none is lost. None adds a dependency.

## Decision
- **Context card, closed and open:** closed, it shows the share (or the tokens used while the window is unknown) and one neutral bar that turns warning at 75% and danger at 90%. The coloured split, the legend, the parts list with shares, the cache note, the plan limits and the actions show only when it is opened, with a divider before the actions.
- **Plan:**
  - The bar is warning-coloured while the plan is under way and success-coloured when every step is done (`Meter` gets a `progress` option).
  - Each step's marker has a hover hint: Done, In progress, Not marked done (the agent left it open and nothing is running), Not started yet.
  - A step still marked "in progress" while nothing is running shows as a static outlined box, not a spinner, because a spinner says something is working.
- **Background tasks:** the task card is the neutral raised surface, not blue; blue stays for "running" (the dot). A command opens its output and a subagent its transcript as a tab (T-075).
- **Team:** each agent row is a button; clicking it opens that agent's live log in a tab of the side panel, from the job's log (`jobs/logStore.ts`, `AgentLogTab.tsx`). Only lines since the app opened are shown, because the log is kept in memory.
- **Pressable lines** show the hand cursor: task rows, Team agents, the Context header and the lines that open.
- **Side panel:** the `+` button sits level with the panel switch and the chat header's buttons when no tab is open, and level with the tabs when there are some. The side panel stays mounted but hidden when closed, so pages keep running.
- **Rejected:** a separate log page for Team agents (the tab keeps the log beside the chat); a spinner on a step nothing is working on.

## Changes
`ChatContextRow.tsx`, `ChatPlanSection.tsx`, `ui/Meter.tsx`, `BackgroundTasksRow.tsx`, `ChatTeamSection.tsx`, `AgentLogTab.tsx` and `jobs/logStore.ts` (new), `JobsView.tsx` (publishes the logs), `SidePanel.tsx`, `ui/Inspector.tsx`.

## Verification
- Typecheck, lint, format and build; checked in the browser dev build: the Context card closed and open, a Team agent's log, a plan with a step left in progress.
- Used in the owner's private build; the orange plan bar was seen on a real chat. The hover hints and the unfinished-step marker are checked in the dev build only so far.
- To add: screenshots of the Context card closed and open, a plan in progress and complete, and a Team agent tab.
