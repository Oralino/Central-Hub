# T-183: A crash in a background thread left things waiting forever

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-26 · **Closed:** 2026-12-26
- **GitHub Issue:** -

## Summary
Since T-179 a panic no longer closes Central. In a thread without a guard it left what the thread was doing stuck: a chat on "Working" that Stop could not end, a build job waiting for a worker or orchestrator that was gone, a review, QA run, tool install or update shown as running, and background checks that stopped until a restart.

## Cause
Those threads released their state only as their last step, which a panic skips.

## Decision
- `guard::caught` runs such a thread's work, and the thread then releases its state and shows a failure: chats (`end_crashed_run`), job workers and drivers, reviews, QA, tool installs and updates, the update check.
- A chat whose event stream closes without a final event gets one, which covers a crash in the threads that read a tool or an API.
- Background loops (pull requests, idle models, memory, browser pages, tool updates) guard each round, so one bad round doesn't end them.
- Every panic leaves a line in `<app data>/crashes.log` with the time, version and place in the code, never the message, which can quote a chat.
- Rejected: going back to closing the app on a panic, which loses every running chat and job.
- Commands (a click, a send) always answer: Tauri drops the call of a command that panics, so the UI would wait forever. `run_command` in `lib.rs` runs every plain command on a blocking thread inside `caught` and rejects the call after a crash; an `async fn` command wraps its body in `guard::answered`. A test in `guard.rs` fails when a command skips this. Commands that ran on the UI thread no longer do, so they can't freeze the window.

## Changes
Branch `fix/T-176-keep-unmerged-work`. New `src-tauri/src/guard.rs`; `chats/runs.rs`, `orchestrator/engine.rs`, `orchestrator/review.rs`, `tools/`, `updater.rs`, `github/mod.rs`, `providers/strata_runtime.rs`, `ram/mod.rs`, `browser/memory.rs`; every command's attribute, and the body of the `async fn` ones. PR #164 (merged). Commits: 7c5c71a "fix: release what a crashed background thread was holding (T-183)", 58f53ac "fix: answer every UI call even when its command crashes (T-183)".

## Verification
- New tests that really panic: a worker's thread (the task fails, the worker is free, the job can end), the same after the work was done (its result is kept), an orchestrator, a review and a QA run (both can be run again).
- Dev app over the debug port with a temporary crash switch, since removed: a crash in the middle of a new chat's reply showed "Failed", wrote its line in `crashes.log`, and the same chat answered the next message; a stream that closed without an end did the same.
- All checks pass. Review by Codex (GPT-6-Luna): one finding fixed (a late crash overwrote a finished task), one dropped (background runs are kept in a separate list and are ended before their entry goes).
- Commands: tests for a crashed async command and for every command being guarded. In the dev app a temporary crash in Send and in search answered at once with "Central had a problem with that. Try again", and an unknown command got an error; afterwards a real reply, saving settings, terminal typing in order, 60 calls at once and every main view worked. Second review: no findings.
- Not tested: real crashes in tool installs, updates and the background loops.
