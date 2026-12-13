# T-074: Context meter uses the window Claude Code reports, with its breakdown and connector states

- **Type:** change
- **Status:** done
- **Opened:** 2026-12-12 · **Closed:** 2026-12-13
- **GitHub Issue:** -
- **Depends on:** T-073 (the control channel of an interactive run; built on top of PR #59)

## Summary
The context meter assumed 200,000 tokens for every Claude Code chat and jumped to 1,000,000 only after a chat had used more than 200k. It was a default, not a reading. Claude Code reports its real window in its `get_context_usage` answer.

## Decision
- **Ask after each reply:** `get_context_usage` over the control channel. `maxTokens` is the window; `categories` of kind "used" (system prompt, system tools, MCP tools, memory files, skills, messages) are the breakdown.
- **Unknown until the first reply:** the meter shows the tokens used, with no percentage or free space, instead of a guess. The 200k figure stays only as a size for handoff budgets, never on screen.
- **Collapsed vs open:** collapsed, the Context card shows the share and one bar. The coloured split, the parts list with shares, the cache note, plan limits and the actions (compact, reset, view handoff) show when opened.
- **Connectors:** `mcp_status` at the start of a run and `mcp_reconnect` for a failed or signed-out server, shown with their live state; the machine's list is the fallback.

## Changes
Branch `feat/T-074-context-window`, cut from `feat/T-073-background-tasks` (pull request #59), because it needs that run's control channel. Ported from a fork; only this ticket's parts.
- Core: `src-tauri/src/providers/claude_cli.rs` (`context_request`, `reconnect_requests`, the parsers for `get_context_usage` and `mcp_servers`/`mcp_status`), `providers/mod.rs` (`ContextCategory`, `McpServerStatus`, events `ContextUsage` and `McpServers`), `providers/process.rs` (a finished reply asks for its context usage and waits up to 4 seconds for the answer before closing the input), `chats/runs.rs` (`record_context`, `reported_window`, `reported_categories`, `set_background_mcp`, `reconnect_mcp`, the `reconnect_mcp_server` command, `get_chat_context` using the reported window, 0 while unknown), `chats/handoff.rs` (a comment: 200,000 is only a handoff budget), `lib.rs`.
- The old 200,000 default and the "bump to 1,000,000 past 200k" rule are removed from the context meter.
- UI: `src/chats/api.ts`, `liveRuns.ts`, `devMock.ts` (context window unknown until a reply, then a breakdown; connectors in each state), `src/components/ChatContextCard.tsx` (tokens only while the window is unknown; Claude Code's parts with tokens and shares plus free space, else the old two-part split), `ChatView.tsx` (reload on a context report; the composer pill shows tokens while unknown), new `ChatConnectorsSection.tsx` (one `Disclosure` row with a `StatusDot` and a Reconnect button per failed or signed-out server, falling back to the Extensions inventory), one line in `src/App.tsx`.
- Screenshots: `brain/work/tickets/shots/T-074/`.

## Verification
- A real `get_context_usage` answer (recorded 2026-12-12, `maxTokens` 1,000,000) is a test fixture: parts of kind "used" only, deferred tools, buffer and free space left out, error answer gives nothing. Also tested: `mcp_servers` of the init line, an `mcp_status` answer (no config or header ever reaches the event), the reconnect lines, the stored window and parts per chat, and that only a listed connector can be reconnected.
- Local, on this branch: `npm ci`, `npm run typecheck`, `npm run lint`, `npm run format:check`, `npm run build`; in `src-tauri`: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` (445 passed, 12 ignored). Two orchestrator tests (`e2e_auto_run_with_built_in_mock_provider_completes`, `raw_model_orchestrator_runs_full_hub_tool_flow_and_records_usage`) time out at their 10 second wait when the machine is busy and pass on a quiet run.
- UI: the dev mock in a plain browser: `context-before-window.png` (tokens only, no percentage), `context-after-window.png` (percentage, bar, parts, free space), `connectors-failed-and-sign-in.png` (a failed and a signed-out server with Reconnect).
- Not checked: a real Tauri window, and a real Claude Code run on this branch. The two real-CLI tests (`real_cli_reports_connectors_and_context_usage`, `real_cli_reconnects_a_failed_connector`) stay `#[ignore]` (about $0.01 each) and were not run for this port.
