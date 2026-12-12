# T-058: Claude Code chats on local models listed under Hub

- **Type:** change
- **Status:** done
- **Opened:** 2026-12-12 · **Closed:** 2026-12-12
- **GitHub Issue:** -
- **PR:** #38

## Summary
A chat that runs Claude Code on a local or API model showed under Claude Code in the sidebar; the owner wants it under Hub.

## Decision
`withVia` (the one place the sidebar index is tagged) now moves Claude Code chats that carry a "model via source" tag into the folder's Hub group, creating it if needed and dropping an emptied Claude Code group. The chats keep tool `claudeCode`, so opening, archiving and deleting still use Claude Code's files. Rejected: changing the stored tool to `hub` (the sessions live in Claude Code's files). Loose chats (no folder) still show a Claude Code icon.

## Changes
- `src/chats/api.ts`: `withVia` regroups.
- Branch: `feat/T-058-hub-group`.

## Verification
- `npm run typecheck` and prettier: pass.
- Owner checked the grouping in the dev app: looks right.
