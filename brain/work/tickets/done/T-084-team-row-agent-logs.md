# T-084: Team row with the chat's job, and a tab with each agent's live log

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-12 · **Closed:** 2026-12-13
- **GitHub Issue:** -
- **Relates to:** T-072 also fills the chat panel's Team row (the newest job started from the chat, its agents with status dots, Open job). This ticket adds the click-through to an agent's log. Whichever merges second adjusts the Team row; this change uses its own file names (`ChatTeamSection.tsx`, `logStore.ts`, `AgentLogArtifact.tsx`).

## Summary
The chat panel's Team row was a stub ("No job running"). A job started from a chat has agents, and what each one is doing was only in the Jobs screen's combined live log.

## Decision
- **Team row:** a Disclosure like Project. The job started from this chat (newest `Job.chatId`): its title and branch, a Meter over its tasks, and one line per agent (status dot, model, role and the task it is on) with "Open in Jobs". With no job: "Idle" and a hint to press Start build job.
- **Agent log:** a line is a button (pointer cursor, hint "Show its log in the panel"). Clicking it opens that agent's live log as a tab of the artifacts panel (a new `agentlog` artifact kind). It shows the lines the agent has written since the app opened, from the job's live log; the log is kept in memory, so older activity is not shown. Read only: Stop and the job's other controls stay in Jobs.
- **Data:** the Jobs screen already owns the log (`useJobFeed`); it publishes the logs and jobs to a small store (`jobs/logStore.ts`) so the tab can read one agent's lines and state without re-rendering the app on every line.
- **Rejected:** a second log in the panel itself (the tab keeps it beside the chat).

## Changes
Branch `feat/T-084-team-agent-logs`:
- `src/jobs/logStore.ts` (new), `src/jobs/JobsView.tsx` (publishes logs and jobs).
- `src/artifacts/store.ts` (`agentlog` kind, id `agentlog:<jobId>:<agentId>`, title the model), `src/artifacts/AgentLogArtifact.tsx` (lazy body), `src/artifacts/ArtifactPanel.tsx` (`BODIES`, tab icon `jobs`).
- `src/components/ChatTeamSection.tsx` (new), `src/components/ContextPanel.tsx` (uses it), `src/App.tsx` (newest job of the open chat, opens the tab).
- `src/ui/ListRow.tsx`: optional `detail` (second line) and `pointer` props; `COMPONENTS.md` updated.
- `src/jobs/devMock.ts`: the mock job belongs to the first mock chat.

## Verification
- `npm ci`, `typecheck`, `lint`, `format:check`, `build`; `cargo fmt --check`, `clippy -D warnings`, `cargo test` (Rust untouched).
- Checked in the browser dev build (`npm run dev`) with the mock job: the Team row with a job, the Idle row, and an agent's log tab. Screenshots in `brain/work/tickets/shots/T-084/`.
- Not checked: the packaged app against a real job (the log needs a running job).
