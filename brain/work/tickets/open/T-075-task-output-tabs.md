# T-075: Open a background command's output or a subagent's work in the panel

- **Type:** feature
- **Status:** open
- **Opened:** 2026-12-12 · **Closed:** -
- **GitHub Issue:** -
- **Depends on:** T-073

## Summary
The background-task row says a command or subagent is running but not what it is doing. A click should show its live output.

## Decision
- **Command:** Claude Code writes its output to `<temp>\claude\<project>\<session>\tasks\<task id>.output`. The panel shows the last 64 KB and refreshes every second while the task is listed, once more when it ends.
- **Subagent:** its `.output` file is empty on Windows; the transcript is `~\.claude\projects\<project>\<session>\subagents\agent-<task id>.jsonl`. It is shown as plain text: the task, what it says, `-> Tool summary` lines and a short `<- result` echo per call.
- **Safety:** read only. Both ids must be plain names (`valid_id`), so no path can leave those folders. If the chat's own session folder has no file, any session's folder with that task id is used (a resumed chat runs under a newer session id).
- **Where it opens:** as a tab of the artifacts panel (a `task` kind), or of the side panel if T-077 lands first.
- **Rejected:** parsing task state from the output; a new Rust watcher (polling a small tail is enough).

## Changes
Branch `feat/T-075-task-output`, ported from the private branch (P-009).
- Core: `chats/task_output.rs` (`read_background_output`), `lib.rs`.
- UI: `TaskOutputTab.tsx`, the click on a task row, `chats/api.ts`, `devMock.ts`.

## Verification
- 7 Rust tests: found under any project folder, resumed session fallback, empty task, 64 KB tail starting on a whole line, subagent transcript to text, missing transcript, ids that could leave the folder.
- The transcript layout was checked against a saved subagent run on the owner's PC.
- To add: screenshots of a command tab and a subagent tab.
