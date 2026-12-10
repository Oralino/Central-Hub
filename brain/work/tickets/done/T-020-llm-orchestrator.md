# T-020: LLM orchestrator and ChatJobCard in ChatView

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-10 · **Closed:** 2026-12-10
- **GitHub Issue:** -

## Summary
Replace the fixed `run_default_driver` for real orchestrator providers with an LLM orchestrator loop that delegates tasks, waits for completion, inspects diffs, merges reviewed worktrees, and finalizes jobs, wire `ChatJobCard` and a build-job trigger into `ChatView` (after mockup approval), hide scratchpad/temp folders from the Projects sidebar, and make picking a folder optional when starting a new chat.

## Decision
- **LLM orchestrator:** Support both API/raw-model orchestrators (`anthropicApi`, `ollama`, `freellmApi`, `strata` via `RawModel::next_step` with hub tool schemas) and Claude Code CLI orchestrators (`claudeCode` via an ephemeral per-job localhost Streamable HTTP MCP server with random bearer auth and `--strict-mcp-config`), adding `wait_for_task` as the 6th hub tool so orchestrators can block cleanly on delegated tasks. Keep `run_default_driver` when `orchestrator_provider` is unset or `mock` so smoke tests continue working.
- **ChatView & sidebar polish:** Wire `ChatJobCard` into `ChatView` after owner mockup approval. Filter out `.gemini\antigravity{,-cli}\{scratch,playground,brain}` and `AppData\Local\Temp` folders in `chats::build_index`. Allow `folder: Option<String>` in `start_chat`/`plan_new` (falling back to the user's home folder when `None`) with a "No folder" option in `FolderPicker`.

## Changes
- Branch `feat/T-020-llm-orchestrator`.
- `src-tauri/src/orchestrator/{mod.rs,model.rs,tools.rs,engine.rs,launchers.rs,hub_mcp.rs,driver.rs,tests.rs}`: added `RawModel` and `ClaudeCli` orchestrator drivers, ephemeral localhost Streamable HTTP MCP server (`127.0.0.1:0`, random bearer token, connection cap, auto-cleanup), `wait_for_task` hub tool, `chat_id` on jobs, orchestrator usage/limit accounting, and unit tests.
- `src-tauri/src/chats/{mod.rs,runs.rs,tests.rs}`: `is_scratch_folder` sidebar filter and optional `folder` (`Option<String>`) in `start_chat`/`plan_new`.
- `src/{App.tsx,components/ChatView.tsx,components/NewChatControls.tsx,chats/api.ts,chats/devMock.ts,chats/liveRuns.ts,jobs/api.ts,jobs/devMock.ts,jobs/StartJobDialog.tsx,jobs/JobsView.tsx,jobs/ChatJobCard.tsx}` and `brain/design/DESIGN.md`: added "No folder" picker option, wired "Start build job" header trigger and inline `ChatJobCard` in `ChatView` per the approved mockup.

## Verification
- After final edits: `npm run typecheck`, `npm run build`, `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, and `cargo test` (`200 passed; 0 failed; 3 ignored`) all passed.
- `code-reviewer` reviewed both Stage 1 (Rust orchestrator/MCP/chats) and Stage 2 (UI wiring); all reported issues were fixed and re-verified.
- `qa-checker` secret, `.env`, debug-leftover, and attribution scans clean (the local username in `chats/tests.rs` flagged by QA was replaced with `alice` and re-verified).
