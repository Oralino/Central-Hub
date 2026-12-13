# T-074: Context meter uses the window Claude Code reports, with its breakdown and connector states

- **Type:** change
- **Status:** open
- **Opened:** 2026-12-12 · **Closed:** -
- **GitHub Issue:** -
- **Depends on:** T-073 (the control channel of an interactive run)

## Summary
The context meter assumed 200,000 tokens for every Claude Code chat and jumped to 1,000,000 only after a chat had used more than 200k. It was a default, not a reading. Claude Code reports its real window in its `get_context_usage` answer.

## Decision
- **Ask after each reply:** `get_context_usage` over the control channel. `maxTokens` is the window; `categories` of kind "used" (system prompt, system tools, MCP tools, memory files, skills, messages) are the breakdown.
- **Unknown until the first reply:** the meter shows the tokens used, with no percentage or free space, instead of a guess. The 200k figure stays only as a size for handoff budgets, never on screen.
- **Collapsed vs open:** collapsed, the Context card shows the share and one bar. The coloured split, the parts list with shares, the cache note, plan limits and the actions (compact, reset, view handoff) show when opened.
- **Connectors:** `mcp_status` at the start of a run and `mcp_reconnect` for a failed or signed-out server, shown with their live state; the machine's list is the fallback.

## Changes
Branch `feat/T-074-context-window`, ported from the private branch (P-005, T-063).
- Core: `providers/claude_cli.rs` (`context_usage`, `mcp_servers`, control lines), `providers/mod.rs` (`ContextUsage`, `McpServers`), `chats/runs.rs` (`context_windows`, `context_categories`, `reconnect_mcp_server`, `get_chat_context`), `chats/handoff.rs` (comment).
- UI: `ChatContextCard.tsx`, `ChatContextRow.tsx`, `ChatConnectorsSection.tsx`, `chats/api.ts`.

## Verification
- A real `get_context_usage` answer saved as a test (`maxTokens` 1,000,000, categories, kinds).
- Rust tests for the parser; typecheck, lint, format, build.
- To add: screenshots of the meter before and after the first reply, collapsed and open.
