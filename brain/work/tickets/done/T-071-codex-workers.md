# T-071: Codex CLI as a build-job worker

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-12 · **Closed:** 2026-12-14
- **GitHub Issue:** -

## Summary
Roster agents with the Codex provider now run in build jobs. Before this, `plan_launch` refused them ("OpenAI and Codex workers are not supported yet"), so a job with a Codex worker failed at its first task.

## Decision
- **Runner:** `codex exec --json --ephemeral --skip-git-repo-check -C <worktree> --sandbox <mode> -` with the task prompt on stdin, inside the worker's Job Object (`providers::process`), like Antigravity. `--ephemeral` keeps job runs out of the owner's Codex session history.
- **Permissions:** the owner's worker setting maps to the Codex sandbox: file edits only = `workspace-write`, full access = `danger-full-access`. Codex can't ask in exec mode, so "Ask every time" stays on file edits, as for Antigravity and the hub tool loop.
- **Model and level:** `--model=<id>` from the roster (left out for an empty model, `default`, or an id starting with `-`, so Codex uses its own default); the thinking level goes in a one-run `-c model_reasoning_effort="<level>"`. Codex documents levels up to `xhigh`, so the hub's `max` is sent as `xhigh`. `-c approval_policy="never"` keeps an owner's `on-request` setting from stalling a headless run; the sandbox still bounds it. The roster's Codex model list now holds the current Codex models (`gpt-6.3-astra`, `gpt-6.2-sol`, `gpt-6.1-terra`, `gpt-6-luna`).
- **Program:** `codex.exe` when found. npm installs only `codex.cmd`, and Rust refuses to start a `.cmd` when an argument holds `%` or a line break, so the shim is bypassed: the run is `node <npm dir>\node_modules\@openai\codex\bin\codex.js ...` with `node.exe` from beside the shim or PATH. Only without Node.js does it fall back to the shim, and a start failure then says why.
- **Sign-in:** the owner's own Codex login (`auth.json` in `CODEX_HOME` or `~/.codex`) is used when present. Otherwise the saved OpenAI API key goes into this worker's environment only, as `CODEX_API_KEY`. Neither case writes `~/.codex/config.toml`. The provider status and the launcher share one check (`openai::codex_logged_in`). `CODEX_API_KEY` is in the worker's environment. Codex passes the whole environment to the commands it runs by default, so each run sets `-c shell_environment_policy.ignore_default_excludes=false`, which drops variables whose names contain `KEY`, `SECRET` or `TOKEN` from those commands. A build that needs such a variable (an `NPM_TOKEN`, say) won't see it in a Codex worker.
- **Shared MCP servers:** the job's shared servers become one-run `-c mcp_servers.<name>.*` overrides. Server env values and HTTP header values never go on the command line: they are set in the worker's environment and Codex is given only the variable names (`env_vars`, `env_http_headers`). Codex's `env_vars` can't rename a variable, so stdio servers share one environment: two servers that set the same name to different values, or a server that sets a name the worker relies on (`PATH`, `CODEX_HOME`, `NODE_OPTIONS`, proxies and similar), stop the task at start with a message naming them. Header values get one variable each (`CENTRAL_HUB_MCP_<server>_H<n>`). Server names that sanitize to the same key get a numbered suffix. Unlike Claude Code's `--strict-mcp-config`, Codex still loads the owner's own servers from `config.toml`; disabling them would mean `--ignore-user-config`, which also drops the owner's model provider settings.
- **Events:** the existing `CodexParser` now also maps `reasoning` items to the "Thought for…" block, `todo_list` items to the task list, declined commands to refused steps, and a multi-file change to "<first file> +N more".
- **Provider status:** Codex counts as installed only when the `codex` program is found (a `~/.codex` folder alone can't run a worker), and as configured when it is signed in or an OpenAI key is saved.
- **Left out:** Codex as the orchestrator (the roster still blocks it) and OpenAI API workers through the hub tool loop (still refused with a pointer to Codex).

## Changes
Branch `feat/T-071-codex-workers`.
- Core: `providers/openai.rs` (command flags, MCP overrides, parser items), `orchestrator/launchers.rs` (`LaunchPlan::CodexCli`, sign-in, registration), `providers/mod.rs` (status).
- UI: Codex model list in `src/roster/api.ts`, dev mock and the job template.

## Verification
- Unit tests: command flags (`--model=`, `max` sent as `xhigh`, approval policy), reasoning/plan/declined/file-change events, MCP overrides with secrets kept off the command line, clashing and reserved variable names, unique server keys, the npm shim bypass, launch plan for `codex`.
- Not yet run against a real Codex install on Windows.
