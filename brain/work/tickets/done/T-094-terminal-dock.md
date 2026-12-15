# T-094: Terminals dock (live agent panes, design C)

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-13 · **Closed:** 2026-12-14
- **GitHub Issue:** -

## Summary
The Jobs screen gets a collapsible Terminals dock under its content: a worker rail on the left and one live pane per worker on the right, with "Take over" and "Hand back" buttons.
Agents keep running headless with parsed events, so the task board, timeline, approvals and Review tab work as before.
Phase 5 of 5 of the roadmap prototype (T-090 to T-094, stacked local branches).

## Decision
- **Reuse, no second terminal stack:** panes are xterm instances built with the same theme and addons as T-076 (`newXterm()` in `src/terminal/sessions.ts`); the shell on take over is the T-076 PTY (`terminal_open`). Overlap checked: T-076 (terminal real shell), T-077 (side panel shell), T-090 (Blocked), T-073 (background tasks).
- **Output pane:** read-only. Each worker's parsed events are formatted to ANSI by the pure `formatLogEntry` (`src/jobs/dockFormat.ts`) and written into a terminal that lives outside React (`dockTerminals.ts`), so it survives collapse and screen changes.
- **Take over is "hold + shell", not typing into the agent:** headless `claude -p` and `agy` take one prompt and read no stdin, so nothing can be typed into them. Take over suspends the worker's whole process tree (Windows Job Object, every thread of every pid in the job) and opens a real shell in the task's worktree in the same pane. Hand back closes the shell and resumes the processes; parsed events continue.
- **Not holdable:** agents that run inside the app (tool loop, API, mock) have no process. `Task.takeoverable` is false for them, the pane stays read-only and shows the reason.
- **Backend:** `Task.held` and `Task.takeoverable` (serde default), `OrchestratorState::take_over` / `hand_back`, commands `job_take_over` / `job_hand_back`, `Job::suspend` / `resume_all` / `is_suspended` in `providers/process.rs`. `held` clears when the task ends. Cancel works while held. The idle watchdog does not count a held run as stuck, and the optional max-runtime clock stops while the worker is held and goes on at Hand back.
- **Dock:** collapsible, drag handle (also arrow keys) to resize, height and collapsed state saved in `localStorage` (clamp 120 px to 60% of the window, default 280). Rail cards show the state chip: Working, Blocked (T-090, reason as tooltip), Done, Failed, "You are typing".
- **Bundle:** the dock is lazy-loaded so xterm stays out of the main chunk.

## Checks
CI's 7 checks pass locally (see the report). The JS side has no test runner, so `formatLogEntry` and the height clamp are pure functions that are not unit-tested; the Rust side has tests for suspend/resume and for take over / hand back.

## Screenshots
`brain/work/tickets/shots/T-094/dock-take-over.png` (browser dev mock).

## Known gaps
- No real take over run against a live `claude` / `agy`; only the process-hold tests and the browser mock.
- Windows only: the non-Windows stub just sets a flag.
- Output is the parsed event stream, not the raw terminal bytes of the CLI.
