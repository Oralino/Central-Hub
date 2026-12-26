# T-171: Agents have lost their mascots

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-26 · **Closed:** 2026-12-26
- **GitHub Issue:** -
- **Branch:** `feat/T-171-mascots-back`

## Summary
After the panel and Jobs redesigns the agent mascots showed only in Home's team list.

## Cause
T-161 dropped them from Jobs, and the new side panel's team and subagent rows drew a logo or status dot only.

## Decision
The owner wants them back. They sit beside the status dot, which still states the state. Claude Code subagents wear the hat of the model their own messages name.

## Changes
`ChatTeamSection.tsx`, `SubagentList.tsx`, `BackgroundTasksRow.tsx`, `jobs/JobTimeline.tsx` (row height 32px to 40px). Later: `Subagent.model` (Rust `providers`, `api.ts`), and a local-model chat no longer borrows the Claude creature.
A real Haiku subagent in a scratch chat (archived after) drew the straw-hat creature, running and finished; Opus and Sonnet hats were not run.

## Verification
Dev app: starts, and a real chat opens with its Overview. Its data had no team runs or jobs, so the rows were checked with sample data in a browser: mascots showed on the Jobs timeline, team member rows and background rows. Checks: typecheck, lint, format and tests pass. Review by one subagent: labels, creature choice and docs fixed. Not tested: a real job or team run, light theme, a narrow window.
