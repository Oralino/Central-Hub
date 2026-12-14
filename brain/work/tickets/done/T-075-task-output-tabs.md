# T-075: Open a background command's output or a subagent's work in the panel

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-12 · **Closed:** 2026-12-13
- **GitHub Issue:** -
- **Depends on:** T-073 (PR #59; this branch is cut from it)

## Summary
The background-task row says a command or subagent is running but not what it is doing. A click should show its live output.

## Decision
- **Command:** Claude Code writes its output to `<temp>\claude\<project>\<session>\tasks\<task id>.output`. The panel shows the last 64 KB and refreshes every second while the task is listed, once more when it ends.
- **Subagent:** its `.output` file is empty on Windows; the transcript is `~\.claude\projects\<project>\<session>\subagents\agent-<task id>.jsonl`. It is shown as plain text: the task, what it says, `-> Tool summary` lines and a short `<- result` echo per call.
- **Safety:** read only. Both ids must be plain names (`valid_id`), so no path can leave those folders. If the chat's own session folder has no file, any session's folder with that task id is used (a resumed chat runs under a newer session id).
- **Where it opens:** as a tab of the artifacts panel (a `task` kind, id `task:<chatId>:<taskId>`, titled with the task description). Click the task text in the Background tasks row.
- **Rejected:** parsing task state from the output; a new Rust watcher (polling a small tail is enough).

## Changes
Branch `feat/T-075-task-output`, cut from `feat/T-073-background-tasks` (PR #59), because it extends that row.
- Core: `src-tauri/src/chats/task_output.rs` (command `read_background_output(chat_id, task_id, agent)`, one shared file lookup for both kinds), `chats/mod.rs`, `lib.rs`.
- UI: new artifact kind `task` in `src/artifacts/store.ts`; lazy body `src/artifacts/TaskArtifact.tsx` (header with the task name and a running / finished badge, scrolling mono block pinned to the end unless the owner scrolls up, Copy and Download of the text); registered in `ArtifactPanel.tsx` (icon `terminal` for a command, `robot` for a subagent); the task text in `BackgroundTasksRow.tsx` is a button that opens it (Stop is unchanged); `src/chats/api.ts` (`readBackgroundOutput`, `TaskOutput`); `src/chats/devMock.ts` (growing sample lines).
- `running` means the task is still in the chat's live `backgroundTasks` list.
- Screenshots: `brain/work/tickets/shots/T-075/`.

## Verification
- 7 Rust tests (`chats::task_output`): found under any project folder, resumed session fallback, empty task, 64 KB tail starting on a whole line, subagent transcript to text, missing transcript, ids that could leave the folder.
- Local, on this branch: `npm ci`, `npm run typecheck`, `npm run lint`, `npm run format:check`, `npm run build`; in `src-tauri`: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test`.
- UI: the dev mock in a plain browser (a "background" prompt leaves a command and a subagent running); screenshots `background-row-hint.png`, `task-command-output.png`, `task-subagent-transcript.png`.
- Not checked: a real Tauri window, or a real Claude Code run on this branch. The transcript layout was checked against a saved subagent run on a Windows PC in the fork.
