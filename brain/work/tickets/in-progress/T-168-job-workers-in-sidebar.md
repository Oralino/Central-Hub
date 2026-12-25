# T-168: Build job tasks and some subagents show as projects in the sidebar

- **Type:** bug
- **Status:** in progress
- **Opened:** 2026-12-25 · **Closed:** -
- **GitHub Issue:** -
- **Branch:** `fix/T-168-job-workers-in-sidebar`

## Summary
The sidebar's Projects list filled up with entries named `task-1`, `task-2` and so on, and a few chat subagents were listed again after T-142 had hidden them.

## Cause
- **Job tasks:** every worker runs in a folder of its own (`<app data>/worktrees/hub/job-…/task-N`), so its session became a project. T-142 only covered chat subagents. T-165 left job chats out of Home's list, not out of the sidebar.
- **Subagents:** the installed app and a dev app share `<app data>/subagents/sessions.json`. Each wrote only the ids it knew itself, so one dropped the other's, and those sessions were listed again (18 of the 77 sessions in the saved logs had no id in the file).

## Decision
- Sessions in a job's own folders (`worktrees/hub`, and `worktrees/runtime`, where an Antigravity lead runs) are left out of the sidebar, Archived and search. They are read in Jobs. Going by folder also covers jobs that already ran, for every tool.
- A lead that runs in the owner's project folder stays in the sidebar, as T-165 decided.
- The file is merged before each write and each read, and lost ids are restored from the saved subagent logs at startup.
- Rejected: a lock file between the two apps. If both save in the same instant one id can still be lost from the file, but the app that wrote it still knows it and adds it again with its next save, and the next start restores it from the logs.

## Changes
`src-tauri/src/chats/mod.rs` (`without_job_folders`), `src-tauri/src/subagents/mod.rs` (`merge_saved_labels`, `restore_labels`, `load_sessions`, `session_labels`, `label_session`), tests for both, ARCHITECTURE.

## Verification
Dev app over the debug port, on the real chat list:
- About 30 job folders were listed as projects before, none after. Chat search returned no job worker.
- The four subagent sessions that were listed before are gone. `sessions.json` went from 85 to 103 ids and lost none.

Checks: `cargo fmt`, clippy, 1,122 Rust tests, ESLint, Prettier and the frontend build pass.

Review: GPT-6-Luna through Central, two findings. The simultaneous save is covered under Decision. The list can pass 2,000 ids in memory, which is harmless because each save trims it.

Not tested: starting a new job or subagent with both apps open (covered by unit tests), light theme (no visual change).
