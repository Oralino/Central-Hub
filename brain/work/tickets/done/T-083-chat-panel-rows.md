# T-083: Chat panel rows: Environment, Plan, Outputs, Changes and Steps

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-12 · **Closed:** 2026-12-13
- **GitHub Issue:** -
- **Relates to:** T-072 (live chat context panel, branch `feat/T-072-chat-context-panel`, not merged). T-072 covers the working state, the folder's changed files, totals, the project and the team. This ticket adds the rows it does not, and overlaps it on two points (plan, changed files), so the owner can take whichever suits. The two use different file names (`ChatLivePanel` and `stats.rs` are T-072's) and can coexist.

## Summary
The chat's panel answers "how full is the context" and "who is on the team", but not "what did the agent write in this chat", "what changed because of it", "what is its plan" or "what did it run". These five read-only rows answer them, from data the hub already has.

## Decision
- **Disclosure rows, below Context:** each of the five is one `Disclosure` row in the same style as This computer, Context, Project and Team, with a closed summary on the row (folder name, "2 of 5", "3 files", "+42 -7", "14 calls") and its open or closed state remembered per row. Changes opens its dialog instead of expanding (`Disclosure` gets an `onActivate` prop for that).
- **Environment:** the chat's folder, its git branch (or "Not a git repository"), and which of CLAUDE.md, AGENTS.md and GEMINI.md the folder has, as dots. A missing folder says so.
- **Plan:** the task list Claude Code keeps while it works (from the live run's `tasks` events), each step with a marker (done, in progress, not started), a hover hint on each marker (`Tooltip`), and a progress bar (`Meter` with a new `progress` option: warning-coloured while under way, success-coloured when all done). A step left "in progress" while no reply is running shows as an outlined marker, not a spinner. The row opens by itself when a plan starts being worked on (`attention`). A chat opened from history has no plan.
- **Outputs:** the files the agent wrote or edited in this chat since the app opened it, newest first, each once, marked created or edited. The three newest are listed; "Show all" opens the full list in a dialog. Built from the live run's tool steps (`LiveChat.steps`, kept apart from `items`, 500 at most).
- **Changes:** what differs from the last commit in the chat's folder: lines added and removed and the file count. A click opens a dialog with each file (status dot, name, folder, +/-), a search box, and All, Changed, New and Deleted filters. It counts only what changed since the chat was opened here (files already uncommitted then are reported as a count, not listed). New files get their line counts. Read only: only `git` read commands run, with a time limit, and the folder comes from the chat itself, never from a path the page sends.
- **Steps:** the tool calls the agent ran in this chat, a count and a list that scrolls, newest at the bottom, the current one marked while a reply runs.
- **Rejected:** a per-chat file list from git alone (it would show the owner's own edits); live file watching (one read after each tool step is enough); a flat "ledger" look for the rows (a separate design proposal, not part of this ticket).

## Changes
Branch `feat/T-083-chat-panel-rows`.
- Core: `src-tauri/src/chats/workspace_info.rs` (`get_chat_environment`, `get_chat_changes`, per-chat baselines, line counts for new files, 11 tests including a temporary git repo), `chats/mod.rs`, `lib.rs`.
- UI: `src/components/ChatPanelRows.tsx` (mounted in `App.tsx` below `ChatContextCard`), `ChatEnvironmentRow.tsx`, `ChatPlanSection.tsx`, `ChatOutputsSection.tsx`, `ChatChangesSection.tsx`, `ChatStepsSection.tsx`, `chatPanelParts.tsx` (the items dialog), `useChatPanelData.ts`.
- Shared: `chats/api.ts` (types and the two calls), `chats/liveRuns.ts` (`steps`), `chats/devMock.ts` (mock data and a created file in the "edit" reply), `ui/Meter.tsx` (`progress`), `ui/Disclosure.tsx` (`onActivate`, pointer cursor), COMPONENTS.md, DESIGN.md, ARCHITECTURE.md.

## Verification
- Rust: `cargo test` runs the 11 `workspace_info` tests on a temporary git repository (modified, added, deleted, untracked and renamed files; a repository with no commit; a long list cut at 200; newest first; files already uncommitted when the chat opened; a second chat in the same repository; a file changed back to its baseline; a folder that is not a repository or is gone). `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` are clean.
- Frontend: `npm run typecheck`, `lint`, `format:check` and `build` pass.
- Browser dev build (plain browser, mock data, not a real Tauri window): a reply that makes a plan and edits files (plan in progress, then complete, Outputs, Steps), the Changes dialog with the search box and each filter, the empty states, a folder that is not a repository, a clean repository, and a stopped reply that leaves a step open. Screenshots in `brain/work/tickets/shots/T-083/`.
- Not run: a real Tauri window with a real Claude Code reply, so the git commands were only exercised by the Rust tests, and the live `tasks` and tool events only through the mock.
