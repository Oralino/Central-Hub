# T-122: Activity panel redesign

- **Type:** change
- **Status:** in progress
- **Opened:** 2026-12-15 · **Closed:** -
- **GitHub Issue:** -

## Summary
The owner asked for a redesign of the chat's Activity panel. They also reported two problems: the subagents and background tasks showed no mascots, and two rows ("Subagents" and "Background tasks") both listed subagents.

## Cause
- No mascots: `SubagentsRow` and `BackgroundTasksRow` never rendered `MascotAvatar`; only Home's team and the Jobs agent panel did.
- Two rows: the Subagents row came from the main agent's spawn calls (T-087), and the Background tasks row from Claude Code's background task list (T-055). That list holds background subagents as well as commands, and nothing matched the two, so a background subagent showed in both.

## Decision
The owner settled the design over nine rounds of mockups, ending with `brain/design/mockups/activity-panel.html` (option 3 with Context look A, approved 2026-12-15). Rejected along the way: a dial or ring for the Context, tabs for Changes, Steps and Outputs, a "Now" section with cards, and three layouts based on other apps.
- Context leads and folds. Closed: a big %, a one-colour bar, the folder, branch and instruction files. Open: the bar splits into Claude Code's own parts (T-074) in chart colours, with the full Environment.
- This computer (local models) sits right under the Context.
- Changes, Steps and Outputs are three tiles (new `StatTile`) that open their detail below.
- One Subagents line joins both lists (`src/chats/subagentLines.ts`), with a mascot per subagent (the terminal creature for commands) and Stop for background work. A task is matched to a background subagent by its description, because the CLI's task list carries no id shared with the spawn call. Two background subagents with the same description are paired in list order.
- Lines that do not apply hide themselves: Team without a job, Plan without a task list, Subagents with nothing spawned.
- Home follows in the same style (owner, 2026-12-15, after the first install). The owner asked for Claude usage first, so Claude Code's five-hour window leads, then its week, then the other providers.
- Left out because the app does not collect them yet: Git status, remote and permission mode in the Environment (in the mockup only).

## Changes
Branch `feat/T-122-activity-panel-redesign`.
- `src/components/ChatContextCard.tsx`: the new Context (unboxed, `ContextEnvironment`, split colours), optional `chat` prop.
- `src/App.tsx`: Context first, then This computer.
- `src/ui/StatTile.tsx` (new), `src/components/ChatWorkTiles.tsx` (new). Changes, Steps and Outputs sections become tile hooks.
- `src/chats/subagentLines.ts` (new, `tests/chats/subagentLines.test.ts`), `src/components/SubagentsRow.tsx`. `BackgroundTasksRow.tsx` and `ChatEnvironmentRow.tsx` are removed.
- `ChatTeamSection` (mascots, hidden without a job), `ChatPlanSection` (hidden without a plan), `ChatPanelRows` (new order, keyed per chat).
- `src/home/HomeSidePanel.tsx`: quota headline (Claude first) with thin bars and readable reset times instead of rings, live job with agent mascots.
- Fix found on the way: the Context's plan limits and Home compared the quota provider with `claudeCode`, but `get_provider_quotas` returns `claude_code`, so the 5-hour and week bars never showed in a real chat. Both now compare through `toProvider`.
- Docs: DESIGN.md "Activity layout" (with Home), COMPONENTS.md "StatTile".

## Verification
- Checks: typecheck, lint, format check, build and `npm test` (79 pass, 8 new for the subagent join). No Rust changed.
- Dev app (`npm run dev:debug`, driven with `cdp.mjs`, real chats viewed only, nothing sent):
  - The Context opens and closes (`aria-expanded`).
  - With the window unknown it shows the tokens used and the parts.
  - Folder, branch and instruction files show from real data: CLAUDE.md and AGENTS.md found, GEMINI.md struck through.
  - A folder that is not a repo shows "not a repo" in the Changes tile and "Not a git repository" in the Environment.
  - The panel re-renders after switching chats.
- Browser mock on the dev app's page (mock chats only):
  - The window known: 5%, a one-colour bar, "Plenty of room". Open: seven parts in distinct colours.
  - Steps tile live: spinner, "working 15s", the current step in the detail.
  - "Show all changes" opens its dialog.
  - A background follow-up subagent shows once with Stop.
  - "background": a command (terminal mascot) and a subagent, each with Stop. Stop removed the command. Clicking the subagent opened its transcript as a side panel tab.
  - The finished subagent folds under "Show 1 finished".
  - Light theme, and the floating Activity card beside the side panel.
- QA (`qa-checker`): all checks passed.
- Review (`code-reviewer`), 10 findings:
  - Fixed: tile overflow (counts shortened, value clipped); "Show all" dialog state carrying over (dialogs moved out of the detail, tiles and Subagents keyed per chat); a failed subagent shown as running; the state drawn twice on subagent lines; an unused return value; the missing COMPONENTS.md entry. Fixes re-tested in the dev app and the mock.
  - Kept: the open Context bar uses part colours instead of amber or red, as designed (the number and badge carry the warning); a pre-existing impure state updater.
  - Documented: the description match limit.
- Home, dev app with real quotas: Claude Code 5h leads (77%, "Resets in 3h 25m · today at 1:20 PM"), then Claude Code week, then Codex 5h, Antigravity week and Codex week. A real chat's open Context now shows the plan limits (5-hour 23%, Week 19%). Mock: the live job with seven agent mascots, the lead window amber at 18% left.
- Home review (`code-reviewer`), 9 findings. Fixed: a long branch crowding the job title; the window list cut before the lead was chosen; values outside 0..100 or not numbers; reset times only in a tooltip (now also read to screen readers); bars read twice; sorting by the label text. Kept: the clock re-render and an uncapped agent list (cheap, rare). QA: all checks passed.
- Not tested: the amber and red Context states in a live chat (no test chat near the limit; they reuse `Meter`'s thresholds and the badge logic); This computer under the Context in a live local-model chat (a JSX order change); Antigravity subagents with the star mascot; a window under 1200px.
