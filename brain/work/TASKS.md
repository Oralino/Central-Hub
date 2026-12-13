# Tasks

Index of open and in-progress tickets. Closed ones: [DONE.md](DONE.md). Template: [tickets/_TEMPLATE.md](tickets/_TEMPLATE.md).

## In progress
- [T-042 Usage charts (token bars, heatmap) and the Tooltip component](tickets/in-progress/T-042-usage-charts-tooltip.md): PR #22
- [T-043 Keep build jobs across restarts](tickets/in-progress/T-043-persist-jobs.md): PR #25
- [T-044 Bring the status docs up to date](tickets/in-progress/T-044-docs-cleanup.md): PR #26
- [T-065 "Ask every time" approvals for Claude CLI runs](tickets/in-progress/T-065-approval-dialog.md): broker, dialog, docked card, timeout setting; PR open on feat/T-065-approval-dialog
- [T-083 Chat panel rows: Environment, Plan, Outputs, Changes and Steps](tickets/in-progress/T-083-chat-panel-rows.md): five read-only Disclosure rows below Context; overlaps T-072; PR open on feat/T-083-chat-panel-rows
- [T-067 One browser tab: dev servers and agent-driven pages](tickets/in-progress/T-067-browser-artifact.md): merges the browser artifact with T-066 web artifacts; PR #51
- [T-080 Chat panel as one Context card and a list of lines](tickets/in-progress/T-080-activity-panel-card-and-lines.md): `LedgerRow` in the kit, the Context card closed to the share and one bar, Project and Team as lines; branch feat/T-080-activity-lines
- [T-084 Team row with the chat's job, and a tab with each agent's live log](tickets/in-progress/T-084-team-row-agent-logs.md): Disclosure Team row, `agentlog` artifact, log store; overlaps T-072
- [T-084 Team row with the chat's job, and a tab with each agent's live log](tickets/in-progress/T-084-team-row-agent-logs.md): Disclosure Team row, `agentlog` artifact, log store; overlaps T-072
- [T-080 Chat panel as one Context card and a list of lines](tickets/in-progress/T-080-activity-panel-card-and-lines.md): `LedgerRow` in the kit, the Context card closed to the share and one bar, Project and Team as lines; branch feat/T-080-activity-lines
- [T-077 Side panel: artifacts as tabs, Activity as its own panel, one panel per chat](tickets/in-progress/T-077-side-panel-shell.md): feat/T-077-side-panel
- [T-078 Several browser tabs, each belonging to a chat](tickets/in-progress/T-078-browser-tabs-per-chat.md): feat/T-078-browser-tabs, builds on T-077
- [T-076 Terminal: a real shell, keeping the agent's command list](tickets/in-progress/T-076-terminal-real-shell.md): ConPTY shell with xterm.js in the terminal artifact; branch feat/T-076-terminal
- [T-073 Claude Code background tasks with a Stop button per task](tickets/in-progress/T-073-background-tasks.md): interactive runs, a task list per chat, Stop per task
- [T-074 Context meter uses the window Claude Code reports, with its breakdown and connector states](tickets/in-progress/T-074-context-window-and-breakdown.md): builds on T-073 (PR #59); `get_context_usage` after each reply, live connector states with Reconnect
- [T-075 Open a background command's output or a subagent's work in the panel](tickets/in-progress/T-075-task-output-tabs.md): a `task` artifact tab; builds on T-073 (PR #59)
- [T-081 Provider mascots for agents](tickets/in-progress/T-081-provider-mascots.md): round animated creature per provider in the Jobs agent list and Home team; branch feat/T-081-mascots
- [T-079 Memory rules for browser pages](tickets/in-progress/T-079-browser-memory-rules.md): suspend after 30 s hidden, discard after 10 min, at most three live pages

## Open
- [T-073 Claude Code background tasks with a Stop button per task](tickets/open/T-073-interactive-runs-background-tasks.md): interactive runs, list, per-task Stop
- [T-074 Context meter uses the window Claude Code reports, with its breakdown and connector states](tickets/open/T-074-context-window-and-breakdown.md): after T-073
- [T-075 Open a background command's output or a subagent's work in the panel](tickets/open/T-075-task-output-tabs.md): after T-073
- [T-076 Terminal: a real shell, keeping the agent's command list](tickets/open/T-076-terminal-real-shell.md): replaces the T-064 command box
- [T-077 Side panel: artifacts as tabs, Activity as its own panel, one panel per chat](tickets/open/T-077-side-panel-shell.md): design proposal, waiting for the owner
- [T-078 Several browser tabs, each belonging to a chat](tickets/open/T-078-browser-tabs-per-chat.md): after T-077 and T-067
- [T-079 Memory rules for browser pages](tickets/open/T-079-browser-memory-rules.md): after T-067
- [T-080 Activity panel as one Context card and a list of lines](tickets/open/T-080-activity-panel-card-and-lines.md): restyles today's rows; works without T-072
- [T-081 Provider mascots for agents and tasks](tickets/open/T-081-provider-mascots.md): in the Jobs and Home agent lists
- [T-082 Activity and side panel details](tickets/open/T-082-panel-details.md): folded into T-073, T-077, T-080, T-083 and T-084
- [T-083 Chat panel rows: Environment, Plan, Outputs, Changes and Steps](tickets/open/T-083-chat-panel-rows.md): read-only rows, overlaps T-072 on plan and changed files
- [T-084 Team row with the chat's job, and a tab with each agent's live log](tickets/open/T-084-team-row-agent-logs.md): works without T-072; shares the Team row with it
- [T-045 Chat titles can start with a `<wake` system prefix](tickets/open/T-045-wake-prefix-in-chat-titles.md): small fix in the title scan

