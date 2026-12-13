# T-043: Keep build jobs across restarts

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-11 · **Closed:** 2026-12-12
- **GitHub Issue:** -

## Summary
Build jobs lived only in memory (`OrchestratorInner.jobs`, a `HashMap`). Closing the hub emptied the Jobs list, the timeline and the results, although each job's `hub/job-<id>` branch stayed in the repo. Now every job is saved to disk and listed again after a restart.

## Decision
- **Store:** one JSON snapshot per job in `<app data>/jobs/<id>.json` (`orchestrator/history.rs`), written with `store::io::write_atomic_verified` (temp file, rename, read back). The `Job` already holds everything the Jobs screen shows (tasks, agents, usage, summary, branch), so the snapshot is the `Job` itself; `Job`, `Task`, `AgentState` and `Usage` gain `Deserialize`.
- **When:** `JobHandle::emit` saves after every `JobUpdated`, `TaskUpdated` and `AgentUpdated` event, outside the job lock. A per-job save lock makes snapshot plus write one step, so two threads can't land an older snapshot last. Usage-only events aren't saved (they come many times a second); the next update or the final status carries the totals. A failed save is logged and never stops the job.
- **Startup:** snapshots load newest first. A job still running when the hub closed comes back **failed**, with "The hub closed while this job was running. Its job branch and any merged work are kept; start a new job to continue.", its queued and running tasks failed and its agents cancelled, and is saved that way. Nothing is resumed: its processes died with their Job Objects.
- **Read-only:** saved jobs come after the live ones in `list_jobs`, and `get_job` falls back to them. Cancel and the orchestrator's hub tools only reach live jobs. The UI needs no change.
- **Limits and safety:** the newest 200 jobs are kept and older files deleted. Only ids made of digits and `-` (the `<secs>-<counter>` ids) become file names. A file that doesn't parse or whose id doesn't match its name is moved aside as `.bad` and logged, never shown. Snapshots hold goals, summaries and paths, never keys.
- **Rejected:** SQLite tables per task and agent (more schema for the same screens; JSON matches the other hub stores); resuming interrupted jobs (their workers are gone, and restarting them is a separate, always-hard change); cleaning an interrupted job's worktrees at startup (git operations on the owner's repos, so left for its own ticket).

## Changes
- `src-tauri/src/orchestrator/history.rs` (new, with tests), `orchestrator/engine.rs` (history in `OrchestratorInner` and `JobHandle`, save on emit, saved jobs in `list_jobs` and `get_job`), `orchestrator/mod.rs`, `orchestrator/model.rs`, `orchestrator/tests.rs`, `providers/mod.rs` (`Usage` deserializes).
- `brain/engineering/ARCHITECTURE.md`.

## Verification
- `cargo test orchestrator::`: 22 passed, including the new `saves_and_loads_newest_first_and_fails_interrupted_jobs`, `a_corrupt_file_is_set_aside_and_odd_names_are_ignored`, `only_the_newest_jobs_are_kept` and `a_job_running_when_the_hub_closed_comes_back_failed`; `e2e_auto_run_with_built_in_mock_provider_completes` now also checks that a restarted state lists the finished job unchanged.
- `cargo fmt --check` clean. Clippy and the full `cargo test` run on Windows CI (on Linux some Windows-only code warns and fails, unrelated).
- To check on Windows: run a mock job, close and reopen the hub, and see it in Jobs; close the hub during a job and see it come back failed.
