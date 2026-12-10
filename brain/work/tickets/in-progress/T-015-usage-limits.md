# T-015: Token and cost tracking, quotas, limit guard

- **Type:** feature
- **Status:** in progress
- **Opened:** 2026-12-10 · **Closed:** -
- **GitHub Issue:** -

Built by an Antigravity agent swarm on 2026-12-10 (phases 1-2), reviewed in its phase 3; finished in Claude Code after Antigravity's usage ran out. Siblings: T-012 to T-017.

## Summary
SQLite usage ledger per job, agent and chat; plan, quota, local and API-billed usage kept apart; Claude Code and Antigravity quotas; optional cost/token limits that stop a job. Code in `usage/`, UI in `src/usage/`.

## Decision
Only API-billed workers carry a USD cost, from a per-model price table (Anthropic first-party rates, 2026-11; unknown API models priced at the highest rate so a cost cap errs early). Every worker usage delta is recorded and checked; a reached limit stops the job with the reason. A corrupt `usage.db` is moved aside; an unopenable one falls back to memory with a warning in the Usage tab.

## Known gaps
- Claude Code and Antigravity report usage while they run (Claude Code input tokens per API call since fix 8), so token limits apply mid-run. An optional max runtime per worker is in Settings.
- Claude Code is recorded as plan usage. A Claude Code worker on the roster's `anthropicApi` provider is recorded as API-billed and priced from tokens.
- Cache-write tokens are not counted in the cost.
- Claude Code workers on the API key also get `--max-budget-usd` set to the job's cost limit.
- The 80% warning is shown once per job in the Jobs log. If `settings.json` can't be read at startup, the limit guard stops jobs (limits unknown) and saves are refused.

## Changes
Branch `feat/T-012-mvp-features` (one branch for T-012 to T-017; commit messages carry T-012). Commits so far:
- `6fd21dc` wip: checkpoint MVP features before review fixes (T-012): the code Antigravity's swarm built, as left when its usage ran out.
- `0c33939` fix: harden worktree sandbox, provider HTTP and job lifecycle (T-012)
- `d239303` fix: match Usage and Jobs UI types to the Rust payloads (T-012)
- Pending: real provider launchers, raw-model tool adapters, usage recording and limit guard, rosters in Jobs.

## Verification
Phase 3 QA: typecheck, build, fmt, clippy, cargo test, secret and attribution scans, icon checks. After the fixes: 174 cargo tests, clippy and fmt clean, frontend build; Usage and Jobs screens checked against the dev mock. Not yet: a real job on each provider, packaged-app smoke test, RAM check.
