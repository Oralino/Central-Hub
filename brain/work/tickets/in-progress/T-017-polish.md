# T-017: Small follow-ups and app icon

- **Type:** change
- **Status:** in progress
- **Opened:** 2026-12-10 · **Closed:** -
- **GitHub Issue:** -

Built by an Antigravity agent swarm on 2026-12-10 (phases 1-2), reviewed in its phase 3; finished in Claude Code after Antigravity's usage ran out. Siblings: T-012 to T-017.

## Summary
256 KB cap on CLI stdout lines, cached backup fingerprints, running-chat dot in the sidebar, the new app icon (Concept 1, picked in the Antigravity session).

## Decision
-

## Changes
Branch `feat/T-012-mvp-features` (one branch for T-012 to T-017; commit messages carry T-012). Commits so far:
- `6fd21dc` wip: checkpoint MVP features before review fixes (T-012): the code Antigravity's swarm built, as left when its usage ran out.
- `0c33939` fix: harden worktree sandbox, provider HTTP and job lifecycle (T-012)
- `d239303` fix: match Usage and Jobs UI types to the Rust payloads (T-012)
- Pending: real provider launchers, raw-model tool adapters, usage recording and limit guard, rosters in Jobs.

## Verification
Phase 3 QA: typecheck, build, fmt, clippy, cargo test, secret and attribution scans, icon checks. After the fixes: 174 cargo tests, clippy and fmt clean, frontend build; Usage and Jobs screens checked against the dev mock. Not yet: a real job on each provider, packaged-app smoke test, RAM check.
