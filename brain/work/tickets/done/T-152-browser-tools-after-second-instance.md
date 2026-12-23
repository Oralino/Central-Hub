# T-152: Chats lose the browser after a second Central has run

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-23 · **Closed:** 2026-12-23
- **GitHub Issue:** -

## Summary
A Claude Code chat reports `hub-browser` as failed with ECONNREFUSED, so its agent can't open or read pages in Central's browser, although Central is running.

## Cause
`browser::mcp::start` binds a random port on each launch and writes it to one shared file, `runtime/browser-mcp.json`. A second Central (the dev app shares the app data folder) overwrites the file, and when it closes the file keeps its dead port. Every later chat of the first Central is given that port.

Seen on 2026-12-23: Central started at 22:35 and listens on 50317. The file was rewritten at 23:31 with port 50433, where nothing listens. Which process wrote it was not recorded; a dev build from 22:53 makes the dev app the likely one.

The same thing happened to two more sets of files in `runtime/`: every launch deleted `approvals/approve-*.json`, and "restored" the project files listed in `browser-agy-leftovers.json`, even while another Central still used them.

## Decision
Each running Central keeps these files in its own folder, `runtime/<process id>/`, made at launch by `run_dir::prepare`.
- **Cleanup:** the next launch cleans folders whose process is gone: it puts back the project files the browser tools touched, then deletes the folder. A process counts as running only if its id is in use by a program with Central's name. Without a process list nothing is deleted.
- **Two launches at once:** a lock file (`runtime/cleanup.lock`) lets one clean at a time. If it stays taken for two seconds, that launch skips the cleanup.
- **Versions up to 0.1.7** keep their files in `runtime/` itself. They are deleted only when no other Central runs, because a chat doesn't start when its config file is missing.
- **Rejected:** one file name per process (three places to change and clean), and cleanup on exit (a crash skips it, and the tokens are useless once the process ends).

A Central up to 0.1.7 that already lost its port stays without the browser until it is restarted.

## Changes
Pull request: https://github.com/Oralino/Central-Hub/pull/145

`src-tauri/src/run_dir.rs` (new), `src-tauri/src/browser/agy.rs`, `src-tauri/src/browser/mcp.rs` (comments), `src-tauri/src/lib.rs`, `brain/engineering/ARCHITECTURE.md`. Branch `fix/T-152-second-instance`.

## Verification
- **Dev app beside the installed 0.1.7:** it made its own folder, and the installed one's `browser-mcp.json` and the approval file of a running chat kept their contents and times.
- **Two Centrals of this version:** each browser server answered with its 7 tools. After one was killed, the other still answered.
- **Restart:** the folders of both earlier runs were gone, and the new one's server answered.
- **Checks:** `cargo test` (1,100 passed, 5 of them new), clippy, `cargo fmt --check`, typecheck, lint and format check pass.
- **Review:** Codex QA. Its finding about two launches at once led to the lock, which it then checked. Two others were checked and not changed: a reused process id, and a folder that can't be created (approvals already return an error).
- **Not tested:** a chat using the browser from start to finish, a real Antigravity reply cut off by a crash (only the unit test covers putting its files back), and two launches at the very same moment.

## Closed
Merged in [PR 145](https://github.com/Oralino/Central-Hub/pull/145). Commits:
- `28f3520` fix: keep each running Central's browser and approval files apart (T-152)
