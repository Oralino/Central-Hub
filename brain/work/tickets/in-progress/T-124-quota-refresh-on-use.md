# T-124: Check a provider's quota only when it was used

- **Type:** change
- **Status:** in progress
- **Opened:** 2026-12-16 · **Closed:** -
- **GitHub Issue:** -

## Summary
Every quota refresh reads all three providers. It runs `agy usage`, which also starts the owner's two Antigravity MCP servers (`ollama-mcp.mjs`, `gateway-mcp.mjs`), starts `codex app-server`, and reads Claude. It takes about 3.7 s. `ChatView` refreshes on every chat switch and when a reply starts and ends (`src/components/ChatView.tsx:287-297`), and the Antigravity reading is reused for only 30 s (`QUOTA_CACHE`, `src-tauri/src/usage/quota.rs:19`). So a message in a Claude Code chat starts `agy`, two MCP servers and Codex, up to twice.

Goal (owner, 2026-12-16): check quotas when they can have changed, and only for the provider that was used.
- Startup: check all providers.
- After a reply: only that chat's provider. A Claude Code chat never starts `agy` or Codex. Claude Code and Codex may not need a process at all, since they report quota while they reply (`note_claude_rate_limit`, `note_codex_rate_limits`); to confirm in code. Antigravity: one `agy usage` after the reply.
- Switching chats: no check; show the last reading.
- When a limit's reset time passes: one refresh of that provider.
- Usage tab refresh button (and opening the Usage tab): check all providers.

## Decision
TBD (design to confirm in code first).

## Changes
Branch `feat/T-124-quota-refresh-on-use`.

## Verification
TBD
