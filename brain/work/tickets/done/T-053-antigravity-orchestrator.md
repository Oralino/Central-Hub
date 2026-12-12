# T-053: Support Antigravity as a build-job orchestrator

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-12 · **Closed:** 2026-12-12
- **GitHub Issue:** -
- **PR:** #34 (`ad7a4f7`, merged `50ad741`)

## Summary
Setting Antigravity as the build-job orchestrator in Roster failed at job start with `"Antigravity is not supported as an orchestrator yet; use Claude Code or an API/local model."`, even though `agy.exe models` provides `gemini-pro-orchestrator-neon`, `gemini-pro-orchestrator`, `gemini-pro-orchestrator-argon`, and Claude Opus/Sonnet 5.5 models. Additionally, `AgentModal` locked the Assistant/orchestrator row's model and thinking level to `"Set in chat"` and didn't expose `gemini-pro-orchestrator*` choices.

## Decision
1. **Antigravity MCP wiring via workspace `.agents/mcp_config.json`:** Empirical check confirmed `agy.exe --settings` rejects `mcpServers`, whereas `agy.exe` discovers `.agents/mcp_config.json` in its working directory and speaks Streamable HTTP JSON-RPC (`initialize`, `notifications/initialized`, `tools/list`, `tools/call`) with `Authorization: Bearer <token>`. Running `agy.exe` inside `ctx.runtime_dir` with an ephemeral `.agents/mcp_config.json` (cleaned up on `HubMcpServer` drop), `--add-dir <repo_path>`, `PermissionMode::Ask`, and session-only `--settings` allowing MCP permission solely for `central-hub` exposes our 6 hub tools without modifying `~/.gemini/config/mcp_config.json` or granting unrestricted file/shell access.
2. **Orchestrator model aliases & suffixes:** `gemini-pro-orchestrator*` models have no effort variants (`-low`/`-medium`/`-high`), so `agy_model` leaves them untouched; legacy Claude short aliases (`"opus"` -> `"claude-opus-5-5"`, `"sonnet"` -> `"claude-sonnet-5-5"`) map cleanly if inherited on an orchestrator row.
3. **Roster orchestrator configuration:** Allow picking the orchestrator's Model and Thinking level in `AgentModal` while keeping Role and Count (`1`) locked, and include `gemini-pro-orchestrator-neon`, `gemini-pro-orchestrator`, and `gemini-pro-orchestrator-argon` in `PROVIDER_META.antigravity.fallbackModels`.

## Changes
- `src-tauri/src/orchestrator/hub_mcp.rs`: added `write_agy_workspace_config` to write ephemeral `<runtime_dir>/.agents/mcp_config.json` with `Bearer` auth and remove it on `HubMcpServer::drop`, plus unit test `agy_workspace_config_is_written_with_bearer_header_and_removed_on_drop`.
- `src-tauri/src/providers/antigravity.rs`: extracted `user_turn_stdin` helper shared by CLI chats/workers and the orchestrator driver.
- `src-tauri/src/orchestrator/driver.rs`: added `OrchestratorBackend::AgyCli`, `run_agy_cli_orchestrator`, shared `run_mcp_cli_orchestrator`, `fail_orchestrator_start`, `build_agy_cli_prompt`, and post-exit `runtime_dir` cleanup.
- `src-tauri/src/orchestrator/launchers.rs` & `tests.rs`: enabled `"antigravity" | "agy"` in `RealLauncher::build` (`PermissionMode::Ask`, session `--settings` allowing only `mcp(central-hub)`, `--add-dir <repo_path>`), updated `agy_model` (keeps `gemini-pro-orchestrator*` unsuffixed, normalizes `"opus"`/`"sonnet"` aliases, trims input), updated `orchestrator_build_failure_emits_failed_log_and_marks_job_failed` to use `"codex"`, and added `antigravity_orchestrator_builds_agy_cli_backend`.
- `src-tauri/src/orchestrator/model.rs`, `engine.rs`, `src/jobs/api.ts`, `src/jobs/StartJobDialog.tsx`, `src/App.tsx`: forwarded `orchestratorEffort` from the Roster lead row through `StartJobRequest` into `OrchestratorContext`.
- `src/roster/api.ts`, `AgentModal.tsx`, `RosterView.tsx`: added `gemini-pro-orchestrator-neon`, `gemini-pro-orchestrator`, and `gemini-pro-orchestrator-argon` to `PROVIDER_META.antigravity.fallbackModels`, allowed configuring Model & Effort on the Orchestrator row in Roster, disabled unsupported orchestrators (`openAi`, `codex`), and disabled Effort when `gemini-pro-orchestrator*` is selected.

### Review fixes
`code-reviewer` reviewed the T-053 diff and flagged 5 findings; all confirmed items were fixed and re-verified:
- Switched `AgyCli` from `PermissionMode::FullAccess` to `PermissionMode::Ask` + session `--settings` granting MCP permission only to `mcp(central-hub)` (verified live with `agy.exe` calling a localhost MCP server).
- Cleaned up `ctx.runtime_dir` after `mcp_server` drops in `run_mcp_cli_orchestrator` so Windows does not leave an empty `cwd` directory behind.
- Kept worker models first in `fallbackModels` while prioritizing `gemini-pro-orchestrator*` first when editing the Orchestrator row, disabled `openAi`/`codex` as orchestrators and disabled Effort for `gemini-pro-orchestrator*`, and trimmed `model` in `agy_model`.

## Verification
- Rust (`src-tauri/`): `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` (**334 passed, 0 failed, 5 ignored**).
- Frontend: `npm run format`, `npm run typecheck`, `npm run lint`, `npm run format:check`, `npm run build` (all exit `0`).
