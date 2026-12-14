# T-073: Claude Code background tasks with a Stop button per task

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-12 · **Closed:** 2026-12-13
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
- **Panel:** one row in the chat's context panel (`ContextPanel` in `src/App.tsx`), built from `Disclosure`, `Button`, `StatusDot` and `Icon`: each task with its description, kind (command or subagent), run time and Stop; with none it says nothing is running.
- **With approvals:** a run asking for "Ask every time" approvals starts through `ApprovalSession::start_interactive` (`process::start_interactive_with_hold`), so the idle limit still pauses while an approval waits. The session's watcher keeps the task's `control` and its `job` (the RAM tracker still reads the job).

## Changes
Branch `feat/T-073-background-tasks`.
- Core: `src-tauri/src/providers/process.rs` (`start_interactive`, `start_interactive_with_hold`, `Control`, the watchdog pause), `providers/claude_cli.rs` (`make_interactive`, `interactive_input`, `stop_request`, the `background_tasks_changed` parser, the empty result that answers a resume notice), `providers/mod.rs` (`BackgroundTask`, `BackgroundTasks`, `RunningTask::with_control/control`), `approvals/session.rs` (`start_interactive`, `watch` keeps `control` and `job`), `chats/runs.rs` (`track_background`, `stop_background_task`, `set_background_tasks`, `untrack_background`, `stop_background_of`, `active_run_count`; Claude Code chats start interactive), `lib.rs` (command `stop_background_task`).
- UI: `src/chats/liveRuns.ts`, `src/chats/api.ts`, `src/chats/devMock.ts` (the "background" prompt), `src/components/BackgroundTasksRow.tsx`, one line in `src/App.tsx`.
- Screenshots: `brain/work/tickets/shots/T-073/`.

## Verification
- Parser shapes copied from a real streaming-input run (Claude Code 2.1.341, 2026-12-12): a background `sleep`, then `stop_task`. The real-CLI tests stay `#[ignore]` (about $0.01 each); they were not run for this port.
- Local, on this branch: `npm ci`, `npm run typecheck`, `npm run lint`, `npm run format:check`, `npm run build`; in `src-tauri`: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` (439 passed, 10 ignored).
- Rust tests: the fake-CLI run lifecycle (outlives its reply while a task runs, stops on request, ends like a one-shot without tasks, cancel and kill clear the list, grace starts after the last task), the id check, a new reply ending only its own chat's waiting runs, the active run count, the parser (one report per change, ambient tasks left out, resume notice result).
- UI: the dev mock in a plain browser; screenshots in `brain/work/tickets/shots/T-073/`: `background-tasks-empty.png`, `background-tasks-two-running.png`, `background-tasks-stopping.png`, `background-tasks-one-left.png`.
- Not checked: the packaged app against a real Claude Code run on this branch (only the fork's earlier real-CLI runs).
