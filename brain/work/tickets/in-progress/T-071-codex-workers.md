# T-071: Codex CLI as a build-job worker

- **Type:** feature
- **Status:** in progress
- **Opened:** 2026-12-12 · **Closed:** -
- **GitHub Issue:** -

## Summary
Roster agents with the Codex provider now run in build jobs. Before this, `plan_launch` refused them ("OpenAI and Codex workers are not supported yet"), so a job with a Codex worker failed at its first task.

## Decision
- **Runner:** `codex exec --json --ephemeral --skip-git-repo-check -C <worktree> --sandbox <mode> -` with the task prompt on stdin, inside the worker's Job Object (`providers::process`), like Antigravity. `--ephemeral` keeps job runs out of the owner's Codex session history.
- **Permissions:** the owner's worker setting maps to the Codex sandbox: file edits only = `workspace-write`, full access = `danger-full-access`. Codex can't ask in exec mode, so "Ask every time" stays on file edits, as for Antigravity and the hub tool loop.
- **Model and level:** `--model` from the roster (left out for an empty model or `default`, so Codex uses its own default); the thinking level goes in a one-run `-c model_reasoning_effort="<level>"`. The roster's Codex model list now holds the current Codex models (`gpt-6.3-astra`, `gpt-6.2-sol`, `gpt-6.1-terra`, `gpt-6-luna`).
- **Sign-in:** the owner's own Codex login (`auth.json` in `CODEX_HOME` or `~/.codex`) is used when present. Otherwise the saved OpenAI API key goes into this worker's environment only, as `CODEX_API_KEY`. Neither case writes `~/.codex/config.toml`.
- **Shared MCP servers:** the job's shared servers become one-run `-c mcp_servers.<name>.*` overrides. Server env values and HTTP header values never go on the command line: they are set in the worker's environment and Codex is given only the variable names (`env_vars`, `env_http_headers`). Unlike Claude Code's `--strict-mcp-config`, Codex still loads the owner's own servers from `config.toml`; disabling them would mean `--ignore-user-config`, which also drops the owner's model provider settings.
- **Events:** the existing `CodexParser` now also maps `reasoning` items to the "Thought for…" block, `todo_list` items to the task list, declined commands to refused steps, and a multi-file change to "<first file> +N more".
- **Provider status:** Codex counts as installed only when the `codex` program is found (a `~/.codex` folder alone can't run a worker), and as configured when it is signed in or an OpenAI key is saved.
- **Left out:** Codex as the orchestrator (the roster still blocks it) and OpenAI API workers through the hub tool loop (still refused with a pointer to Codex).

## Changes
Branch `feat/T-071-codex-workers`.
- Core: `providers/openai.rs` (command flags, MCP overrides, parser items), `orchestrator/launchers.rs` (`LaunchPlan::CodexCli`, sign-in, registration), `providers/mod.rs` (status).
- UI: Codex model list in `src/roster/api.ts`, dev mock and the job template.

## Verification
- Unit tests: command flags, reasoning/plan/declined/file-change events, MCP overrides with secrets kept off the command line, launch plan for `codex`.
- Not yet run against a real Codex install on Windows.
