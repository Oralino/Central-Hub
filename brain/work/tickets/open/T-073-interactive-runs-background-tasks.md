# T-073: Claude Code background tasks with a Stop button per task

- **Type:** feature
- **Status:** open
- **Opened:** 2026-12-12 · **Closed:** -
- **GitHub Issue:** -

## Summary
Claude Code can leave a command or a subagent running after its reply ends. The hub could not see them and could not stop one without killing the whole run. This ticket runs Claude Code chats with their input open, lists the running tasks, and gives each its own Stop.

## Decision
- **Streaming input:** a Claude Code chat runs with `--input-format stream-json`. The prompt goes in as an `initialize` request and a user message, and the input stays open (`providers::process::start_interactive`, `RunningTask::control`).
- **Listing:** `system/background_tasks_changed` becomes a `BackgroundTasks` event (id, kind, description, start time). `ambient` entries (watchers) are left out.
- **Alive while tasks run:** a listed task pauses the idle timer and keeps the event stream open after `Done`. When the reply is done and no task is left, the input is closed so the CLI exits, as a one-shot run does.
- **Stop:** a `stop_task` control request for one task id. The hub only accepts ids the run listed.
- **A new message** in the chat ends that chat's waiting runs (version 1; the card says so).
- **Rejected:** killing the whole process for one task; polling the CLI's output files for task state.
- **Panel:** one row in the live chat context panel (T-072) with the tasks, their run time and Stop. The row is written after T-072 lands.

## Changes
Branch `feat/T-073-background-tasks`, ported from the private branch (P-001).
- Core: `providers/process.rs` (`start_interactive`, `Control`), `providers/claude_cli.rs` (`make_interactive`, stop line, parser), `providers/mod.rs` (`BackgroundTask`, `BackgroundTasks`), `chats/runs.rs` (`track_background`, `stop_background_task`, active run count), `lib.rs`.
- UI: `chats/liveRuns.ts`, `chats/api.ts`, `devMock.ts`, `BackgroundTasksRow.tsx`.

## Verification
- Parser shapes copied from a real streaming-input run (Claude Code 2.1.341, 2026-12-12): a background `sleep`, then `stop_task`.
- Rust tests for the run lifecycle, the id check, and a new reply ending its own chat's runs; a real-CLI test (ignored, about $0.01).
- To add: screenshots of the row with two tasks and while stopping.
