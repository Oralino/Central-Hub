# T-168: Build job tasks and some subagents show as projects in the sidebar

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-25 · **Closed:** 2026-12-25
- **GitHub Issue:** -
- **Branch:** `fix/T-168-job-workers-in-sidebar`, PR https://github.com/Oralino/Central-Hub/pull/157

## Summary
The sidebar's Projects list filled up with entries named `task-1`, `task-2` and so on, and a few chat subagents were listed again after T-142 had hidden them.

## Cause
- **Job tasks:** every worker runs in a folder of its own (`<app data>/worktrees/hub/job-…/task-N`), so its session became a project. T-142 only covered chat subagents. T-165 left job chats out of Home's list, not out of the sidebar.
- **Subagents:** the installed app and a dev app share `<app data>/subagents/sessions.json`. Each wrote only the ids it knew itself, so one dropped the other's, and those sessions were listed again (18 of the 77 sessions in the saved logs had no id in the file).

## Decision
- Sessions in a job's own folders (`worktrees/hub`, and `worktrees/runtime`, where an Antigravity lead runs) are left out of the sidebar, Archived and search. They are read in Jobs. Going by folder also covers jobs that already ran, for every tool.
- A lead that runs in the owner's project folder stays in the sidebar, as T-165 decided.
- Scratch chats (owner, 2026-12-25) are not projects either: a path with a `scratchpad` folder, or a last folder named `scratch`, `scratch-pad`, `…-scratch` or `…-scratchpad`, but not `…-from-scratch`. They go under Chats, so a real chat in such a folder can still be found. Central's own chats in a temp folder do the same.
- Test chats (owner, 2026-12-25): made in a `-scratch` folder and archived after the test, now a rule in CLAUDE.md. Test folder names such as `t130` or `probe` are not built into the app, since other people's projects may be called that.
- The file is merged before each write and each read, and lost ids are restored from the saved subagent logs at startup.
- Rejected: a lock file between the two apps. If both save in the same instant one id can still be lost from the file, but the app that wrote it still knows it and adds it again with its next save, and the next start restores it from the logs.

## Changes
`src-tauri/src/chats/mod.rs` (`without_job_folders`, `is_scratch_named`, `build_index_with`), `src-tauri/src/subagents/mod.rs` (`merge_saved_labels`, `restore_labels`, `load_sessions`, `session_labels`, `label_session`), tests for both, ARCHITECTURE, CLAUDE.md (test chats).

Commits:
- `f4fa6a5` fix: keep build job tasks and subagents out of the sidebar's projects (T-168)
- `c7acb36` fix: keep scratch chats out of Projects and archived Antigravity chats in Archived (T-168, T-169)

## Verification
Dev app over the debug port, on the real chat list:
- About 30 job folders were listed as projects before, none after. Chat search returned no job worker.
- The four subagent sessions that were listed before are gone. `sessions.json` went from 85 to 103 ids and lost none.
- No scratch, temp or job folder is left in Projects; the three `t034-probe` chats moved to Chats.
- A subagent's chat still opens: clicked Sonnet Coder in a chat's Team list and read its conversation. The chat's 36 subagents are all listed.
- 58 old test chats were archived with `archive_chat` (none deleted). Projects went from about 50 entries to 16.

Checks: `cargo fmt`, clippy, 1,123 Rust tests pass. ESLint, Prettier and the frontend build passed on the first commit; no frontend file changed after it.

Review: GPT-6-Luna through Central, two findings. The simultaneous save is covered under Decision. The list can pass 2,000 ids in memory, which is harmless because each save trims it. Two follow-ups on the scratch rule and T-169: `-scratchpad` names were added; a worktree of a repo in a scratch folder follows its repo on purpose.

Not tested: starting a new job or subagent with both apps open (covered by unit tests), light theme (no visual change).
