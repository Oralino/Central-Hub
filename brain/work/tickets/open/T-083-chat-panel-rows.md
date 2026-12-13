# T-083: Chat panel rows: Environment, Plan, Outputs, Changes and Steps

- **Type:** feature
- **Status:** open
- **Opened:** 2026-12-12 · **Closed:** -
- **GitHub Issue:** -
- **Relates to:** T-072 (live chat context panel). T-072 covers the working state, the folder's changed files, totals, the project and the team. This ticket adds the rows it does not, and overlaps it on two points (plan, changed files) so the owner can take whichever suits.

## Summary
The chat's panel answers "how full is the context" and "who is on the team", but not "what did the agent write in this chat", "what changed because of it", "what is its plan" or "what did it run". These five read-only rows answer them, from data the hub already has.

## Decision
- **Environment (lines, no box):** the chat's folder, its git branch (or "Not a git repository"), and which of CLAUDE.md, AGENTS.md and GEMINI.md the folder has, as dots. A missing folder says so.
- **Plan:** the task list Claude Code keeps while it works (from the live run's `tasks` events), each step with a marker (done, in progress, not started), and a progress bar. A chat opened from history has none.
- **Outputs:** the files the agent wrote or edited in this chat since the app opened it, newest first, each once, marked created or edited. The three newest are listed; "Show all" opens the full list in a dialog. Built from the live run's tool steps.
- **Changes:** what differs from the last commit in the chat's folder: lines added and removed and the file count. A click opens a dialog with each file (status dot, name, folder, +/-), a search box, and All, Changed, New and Deleted filters. It counts only what changed since the chat was opened here (files already uncommitted then are reported as a count, not listed). New files get their line counts. Read only.
- **Steps:** the tool calls the agent ran in this chat, a count and a list that scrolls, newest at the bottom, the current one marked while a reply runs.
- **Rejected:** a per-chat file list from git alone (it would show the owner's own edits); live file watching (one read after each tool step is enough).

## Changes
Branch `feat/T-083-chat-panel-rows`.
- Core: `src-tauri/src/chats/workspace_info.rs` (`get_chat_environment`, `get_chat_changes`, line counts for new files, tests with a temp git repo), `chats/mod.rs`, `lib.rs`.
- UI: `ChatEnvironmentRow.tsx`, `ChatPlanSection.tsx`, `ChatOutputsSection.tsx`, `ChatChangesSection.tsx`, `ChatStepsSection.tsx`, `chatPanelParts.tsx` (the items dialog), `useChatPanelData.ts`, `chats/api.ts`, `devMock.ts`; each row is a `Disclosure` row of the panel.

## Verification
- Rust tests on a temporary git repository (modified, added, deleted, untracked, renamed files; files already uncommitted when the chat opened; a folder that is not a repository).
- Used in a private build; checked in the browser dev build: a reply that makes a plan and edits files, the changes dialog with each filter.
- To add: screenshots of each row and of the dialog.
