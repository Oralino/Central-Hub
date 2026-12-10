# T-005: Plugins, MCP servers and skills tab

- **Type:** feature
- **Status:** open
- **Opened:** 2026-12-09 · **Closed:** -
- **GitHub Issue:** -

## Summary
Owner request (2026-12-09): the hub should be able to use Claude mods/plugins, MCP servers and similar extensions, and show all of them in their own tab. Needs a UI mockup approved before building, and a decision on which sources it reads (Claude Code's plugins, MCP config, skills and agents; Antigravity's and Codex's equivalents) and whether the tab only views them or also enables, disables and adds them.

## Decision
Owner answers (2026-12-09), after mockup v1 of the tab:
- **Full management:** list, details, turn on/off, and also add, edit and remove MCP servers and install plugins, writing to each tool's own config (Claude Code: `~/.claude.json`, `~/.claude/settings.json`, `~/.claude/plugins`; Antigravity: `~/.gemini/config/mcp_config.json`, `plugins/`, `skills/`; Codex: `~/.codex/config.toml` once installed). These are explicit owner actions, unlike provider settings (CLAUDE.md always-hard rule), so every write shows a preview and keeps a backup.
- **Sharing across tools, per extension:** an extension can be made available to hub agents on other tools (e.g. Antigravity's `ollama` MCP server for Claude Code workers). The hub passes it to that worker process only (`--mcp-config` style), never by editing the other tool's config.
- **claude.ai connectors:** shown read-only (Gmail, Drive, Vercel and so on), managed on claude.ai.
- Inventory found on this PC: Claude Code MCP `3daistudio`, plugin `team-progress` (Agent Progress Mod), skill `developing-with-streamlit`, 6 agents; Antigravity MCP `gateway`, `ollama`, `render`, 4 plugins, 2 skills, 6 migrated agents; Codex not installed.

## Changes
-

## Verification
-
