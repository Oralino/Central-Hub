# T-169: Archived Antigravity chats disappear from Archived

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-25 · **Closed:** 2026-12-25
- **GitHub Issue:** -
- **Branch:** `fix/T-168-job-workers-in-sidebar` (with T-168), PR https://github.com/Oralino/Central-Hub/pull/157

## Summary
An Antigravity chat archived in Central left the sidebar but later dropped out of Archived as well, so it couldn't be brought back.

## Cause
Archiving sets a flag in Antigravity's own databases and saves the chat in Central's list. Antigravity's CLI later writes its flag back to 0. The sidebar goes by Central's list, Archived only went by the flag.

## Decision
Archived also goes by Central's own list, as it does for Codex and Claude Code. Rejected: setting the flag again on every start, which keeps writing to another tool's database.

## Changes
`src-tauri/src/chats/mod.rs` (`collect_archived`), the archive test in `chats/tests.rs`.

Commits:
- `c7acb36` fix: keep scratch chats out of Projects and archived Antigravity chats in Archived (T-168, T-169)

## Verification
Dev app, real data: 7 of 24 archived `t130-scratch` chats were listed before the fix, all 24 after. 34 more chats archived, and Archived then listed 140 chats with no duplicates. The unit test resets the flag and unarchives. Checks and review: see [T-168](T-168-job-workers-in-sidebar.md).

Not tested: bringing a chat back by clicking in Archived (the unit test covers the command).
