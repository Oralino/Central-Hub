# T-034: Chat engine "Claude Code tools" on local and API models

- **Type:** feature
- **Status:** open
- **Opened:** 2026-12-11 · **Closed:** -
- **GitHub Issue:** -

## Summary
A new chat with a Local · API model and the engine "Claude Code tools" runs Claude Code against that model. It can read, edit and run commands in the folder, under the chosen permission mode. The chat is a normal Claude Code session: its history, sidebar entry and Continue use the T-010/T-011 code. The sidebar tags it with the model ("· qwen38 via Ollama"). Depends on T-033 (picker). Always-hard areas: agent process lifecycle, credentials, provider settings only in the worker's environment.

## Decision
- **One env builder.** Move the worker-only environment out of `RealLauncher::claude_command` (`src-tauri/src/orchestrator/launchers.rs:137-161`) into a shared function, for example `providers::claude_env(backend, store) -> (env, env_remove)`. Build jobs and chats then point Claude Code at a backend the same way: it strips `ANTHROPIC_API_KEY`, `ANTHROPIC_AUTH_TOKEN` and `ANTHROPIC_BASE_URL` from the child, then sets the backend's own variables. Keys go only into that one child's environment, never into config files, logs or UI state. The owner's Claude Code settings are never touched.
- **The backend is remembered per chat.** On resume, Claude Code must get the same environment, or it would switch the chat to the owner's plan model. The hub keeps a small map in app data (`chat_backends.json`: session id → source and model, no secrets), written when `Started` gives the session id. `plan_run` reads it and applies the environment on every Continue. A chat that isn't in the map runs as today.
- **Sidebar tag:** `ChatSummary` gets an optional `via` label from that map.
- **Model flag:** `--model <id>` with the source's model id, checked against the T-033 catalog so it can't be read as a flag (the same rule as T-011). No effort flag unless the source reports levels.
- **Anthropic API spend:** chats get the `--max-budget-usd` limit from Settings > Job limits, as workers do.
- **Rejected:** writing `ANTHROPIC_BASE_URL` into Claude Code settings or a profile. It would change the owner's global tool config.

## Changes
- `src-tauri/src/providers/` (shared env builder), `src-tauri/src/orchestrator/launchers.rs` (uses it), `src-tauri/src/chats/runs.rs` (`plan_new` and `plan_run` with a backend), `src-tauri/src/chats/` (backend map, `via`), `src/chats/*`, `src/chats/ProjectsTree.tsx` (tag).
- Docs: `ARCHITECTURE.md`, `WALKTHROUGH.md`.

## Verification
- Planned: unit tests (env stripped and set per backend, no key in args, map round trip, resume applies the env); a real chat on Ollama `qwen38-27b-64k` that reads a file, continued once, with no `claude`/`node` processes left after Stop; `code-reviewer` and `qa-checker` (always-hard areas).
