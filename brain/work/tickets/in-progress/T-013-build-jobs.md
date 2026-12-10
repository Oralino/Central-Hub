# T-013: Build jobs: worktrees, orchestrator engine, hub tool loop

- **Type:** feature
- **Status:** in progress
- **Opened:** 2026-12-10 · **Closed:** -
- **GitHub Issue:** -

Built by an Antigravity agent swarm on 2026-12-10 (phases 1-2), reviewed in its phase 3; finished in Claude Code after Antigravity's usage ran out. Siblings: T-012 to T-017.

## Summary
A job runs on its own `hub/job-<id>` branch; each task gets an isolated git worktree. The engine assigns tasks to workers, collects their events, reviews and merges. Raw models run in the hub's tool loop confined to the worktree with a command allowlist. Code in `workspace/`, `orchestrator/`, `harness/`.

## Decision
Never touches the owner's checked-out branch. Worker reservation, cancel and finish are ordered under the job lock so no worker is double-booked and no task is orphaned (review fix 0c33939). The sandbox refuses `.git` writes through any Windows path alias and git options or paths that leave the worktree. Known limit: allowlisted `node`, `python` and `cargo` can still read anywhere; there is no OS-level filesystem sandbox. Real workers: Claude Code and Antigravity CLIs in a Job Object, raw models (Anthropic API, Ollama, FreeLLMAPI, Strata) through the tool loop; OpenAI/Codex deferred (owner has no OpenAI account). Jobs still use the built-in driver: no LLM orchestrator yet.

## Known gaps
- No LLM orchestrator yet: a job's tasks are assigned by the built-in driver (one task per worker), not by the roster's Assistant model calling the hub tools.
- Worker permissions are a setting (Settings > Build-job workers, owner 2026-12-10): default file edits only; opt-in Full access runs Claude Code with `bypassPermissions`, Antigravity with `--dangerously-skip-permissions`, and lets hub workers run any program. Full access is not confined to the worktree.
- The hub adds no caps of its own (owner 2026-12-10): no tool-loop turn limit, and Anthropic replies stream at the model's own output limit from the Models API. Runs are bounded by the owner's job limits and cancel.
- Strata in the hub tool loop uses the URL `strata connect` reports as its OpenAI-compatible root; not yet tried against a running Strata.
- None of the real providers has run a job end to end yet.

## Changes
Branch `feat/T-012-mvp-features` (one branch for T-012 to T-017; commit messages carry T-012). Commits so far:
- `6fd21dc` wip: checkpoint MVP features before review fixes (T-012): the code Antigravity's swarm built, as left when its usage ran out.
- `0c33939` fix: harden worktree sandbox, provider HTTP and job lifecycle (T-012)
- `d239303` fix: match Usage and Jobs UI types to the Rust payloads (T-012)
- Pending: real provider launchers, raw-model tool adapters, usage recording and limit guard, rosters in Jobs.

## Verification
Phase 3 QA: typecheck, build, fmt, clippy, cargo test, secret and attribution scans, icon checks. After the fixes: 174 cargo tests, clippy and fmt clean, frontend build; Usage and Jobs screens checked against the dev mock. Not yet: a real job on each provider, packaged-app smoke test, RAM check.
