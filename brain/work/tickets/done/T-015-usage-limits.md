# T-015: Token and cost tracking, quotas, limit guard

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-10 · **Closed:** 2026-12-10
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
Merged into `main` via [PR #8](https://github.com/Oralino/Central-Hub/pull/8) (`9a1d05c`, branch `feat/T-012-mvp-features`), with follow-up robustness fixes in T-018 and T-019:
- `6fd21dc` wip: checkpoint MVP features before review fixes (T-012)
- `0c33939` fix: harden worktree sandbox, provider HTTP and job lifecycle (T-012)
- `d239303` fix: match Usage and Jobs UI types to the Rust payloads (T-012)
- `5a36699` feat: run real workers in build jobs and enforce usage limits (T-012)
- `ca44176` docs: add tickets for the MVP features (T-012)
- `247d7d7` feat: worker permission setting and no hub-imposed output or turn caps (T-012)
- `f737d31` fix: workspace, sandbox, Strata, settings and limit robustness (T-012)
- `58d794c` fix: job view state, async guards, accessibility, cancel hooks, store robustness and Ollama context window (T-018)
- `40db73f` fix: accept uncanonicalized worktree root prefix in sandbox absolute paths (T-012)

## Verification
- CI green on PR #8 (`9a1d05c`) and PR #10 (`d60bcc6`): `193 cargo tests` passing (3 ignored), `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check`, `npm run typecheck`, `npm run build`.
- Release checks on `main`: `npm run tauri build` built `src-tauri/target/release/central-hub.exe` and `Central Hub_0.1.0_x64-setup.exe` (2.76 MiB); `scripts/measure-ram.ps1` launched the packaged exe cleanly at `96.8 MB` PrivateWS (7 processes, under the 200 MB target); repo and `dist/` secret/attribution scan clean.
- Manual owner verification remaining: live end-to-end build job per external provider (Anthropic API, Claude Code, Antigravity, Ollama, Strata).
