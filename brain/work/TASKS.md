# Tasks

Index of open and in-progress tickets. Closed ones: [DONE.md](DONE.md). Template: [tickets/_TEMPLATE.md](tickets/_TEMPLATE.md).

## In progress
- [T-102 Usage chip follows the picked model, Claude Code usage loads at launch](tickets/in-progress/T-102-usage-chip-per-provider.md): chip shows Gemini, Claude / GPT or Claude Code usage by model, none for local and API; saved Claude reading plus a launch-time probe
- [T-096 Branch picker and a two-row chat box](tickets/in-progress/T-096-branch-picker.md): pick, create and see the git branch a chat works in, next to the folder button; chat box in two rows that shorten text, then turn into icons (100 px name floor)
- [T-089 Chat upgrade: composer, reading, files, controls, approvals in the chat](tickets/in-progress/T-089-chat-upgrade.md): attachments, slash commands, @ files, drafts and voice; find in chat, question cards, chat search, quotes; file cards, viewer, tables, charts; model menu, usage chip, text settings; permission cards in the chat
- [T-096 Model menu gets an API tab](tickets/in-progress/T-096-model-menu-api-tab.md): Anthropic API, OpenAI API and FreeLLM move out of Local into their own tab
- [T-073 Claude Code background tasks with a Stop button per task](tickets/in-progress/T-073-background-tasks.md): interactive runs, a task list per chat, Stop per task; feature merged in PR #59, follow-up API spend cap in PR #56 (open)
- [T-100 The agent's answer after a background subagent never shows](tickets/in-progress/T-100-reply-after-background-subagent.md): the CLI's own next turn after a background subagent ends reaches the chat
- [T-072 Live chat context panel](tickets/in-progress/T-072-live-chat-context-panel.md): Steps live line and This chat totals (cost, tokens, time, per-turn bars, RAM, models) in the chat panel's list; PR #69
- [T-090 Blocked status and Windows notifications](tickets/in-progress/T-090-blocked-notifications.md): Blocked state, "Needs you" inbox, native toasts; roadmap phase 1; branch feat/T-090-blocked-notifications
- [T-091 PR and CI loop](tickets/in-progress/T-091-pr-ci-loop.md): Review tab, PR from task summaries, CI checks in app, user-only Merge; roadmap phase 2; branch feat/T-091-pr-ci-loop
- [T-092 Reviewer and QA gates](tickets/in-progress/T-092-review-qa-gates.md): reviewer verdict, QA run, gate in merge and PR; roadmap phase 3; branch feat/T-092-review-qa-gates
- [T-093 Rule-based routing](tickets/in-progress/T-093-routing-rules.md): ordered rules pick the agent, reviewer and QA agent for a task; Settings card, test panel, "Routed by" badge; roadmap phase 4; branch feat/T-093-routing-rules
- [T-094 Terminals dock](tickets/in-progress/T-094-terminal-dock.md): live pane per worker on the Jobs screen, Take over holds the agent and opens a shell in its worktree, Hand back resumes it; roadmap phase 5; branch feat/T-094-terminal-dock

## Open
- [T-082 Activity and side panel details](tickets/open/T-082-panel-details.md): folded into T-073, T-077, T-080, T-083 and T-084
- [T-045 Chat titles can start with a `<wake` system prefix](tickets/open/T-045-wake-prefix-in-chat-titles.md): small fix in the title scan

