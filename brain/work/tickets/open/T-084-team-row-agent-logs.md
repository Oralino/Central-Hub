# T-084: Team row with the chat's job, and a tab with each agent's live log

- **Type:** feature
- **Status:** open
- **Opened:** 2026-12-12 · **Closed:** -
- **GitHub Issue:** -
- **Relates to:** T-072 also fills the chat panel's Team row (the newest job started from the chat, its agents with status dots, Open job). This ticket adds the click-through to an agent's log; if T-072 merges first, the log tab is added to its rows instead.

## Summary
The chat panel's Team row is a stub ("No job running"). A job started from a chat has agents, and what each one is doing is only in the Jobs screen's combined live log.

## Decision
- **Team row:** the job started from this chat (`Job.chatId`): its title and branch, a progress bar over its tasks, and one line per agent (model, role, the task it is on, a status dot), with "Open in Jobs". With no job: "Idle".
- **Agent log:** a line is a button. Clicking it opens that agent's live log as a tab of the artifacts panel (a new `agentlog` artifact kind). It shows the lines the agent has written since the app opened, from the job's live log; the log is kept in memory, so older activity is not shown. Read only: Stop and the job's other controls stay in Jobs.
- **Data:** the Jobs screen already owns the log (`useJobFeed`); it publishes it to a small store (`jobs/logStore.ts`) so the tab can read one agent's lines without re-rendering the app on every line.
- **Rejected:** a second log in the panel itself (the tab keeps it beside the chat).

## Changes
Branch `feat/T-084-team-agent-logs`: the Team row, `AgentLogArtifact.tsx` (an artifact body), `jobs/logStore.ts`, `JobsView.tsx` (publishes the logs), the `agentlog` kind in `artifacts/store.ts`, the panel's `BODIES` and icons, `devMock.ts`.

## Verification
- Typecheck, lint, format, build; checked in the browser dev build with a job's agents and their log lines.
- To add: screenshots of the row and of an agent's tab.
