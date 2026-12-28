# T-166: A pull request stays "failed" when its folder is gone

- **Type:** bug
- **Status:** in progress
- **Opened:** 2026-12-25, **Closed:** -
- **GitHub Issue:** -

## Summary
Found with a real job after T-165 (deleted since, at the owner's request). The scratch repository's folder was deleted while its pull request was open with a failing check. Home, Needs you and the job keep saying that its checks failed, also after the pull request was closed on GitHub.

## Cause
`GitHub::refresh` (`src-tauri/src/github/mod.rs`) runs `gh` inside the job's folder. Without the folder every refresh fails, the poller only logs that, and the last state stays.

## Decision
Open. The same happens when the folder's GitHub account is no longer set. The job keeps the pull request's URL, so `gh pr view <url>` could read it without the folder. If that fails too, the row should say that the state can't be read, with a way to dismiss it.

## Changes
-

## Verification
-
