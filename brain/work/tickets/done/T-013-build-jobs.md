# T-013: Build jobs: worktrees, orchestrator engine, hub tool loop

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-10 · **Closed:** 2026-12-10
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
