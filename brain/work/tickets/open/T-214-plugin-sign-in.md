# T-214: A plugin that needs a sign-in is treated as ready

- **Type:** bug
- **Status:** open
- **Opened:** 2026-12-29, **Closed:** -
- **GitHub Issue:** -

## Summary
Some plugins bring their own online server (Linear, Notion, Slack and others). After adding one from a chat card, Central shows no sign-in and tells the chat to continue. The chat then can't do what was asked.

Seen with the Linear plugin, 2026-12-29:
- **Claude Code:** the chat reported that `plugin:linear:linear` needs authentication and told the owner to run `/mcp` in a terminal.
- **Codex:** the chat only said it saw no Linear tools yet, with no reason.

## Cause
Central asks for a sign-in only when the added option runs online (`ReviewDialog.tsx`, `option.runs === "online"`). A plugin is always recorded as "not needed", without looking at the servers it brings.

## Decision
Not made yet. What is known:
- `claude mcp login` accepts the plugin's server name (`plugin:linear:linear`): it only refused because it had no terminal. `signin.rs` already runs that command in a hidden one, so the same path may work. Not completed.
- Codex's Linear plugin lists a ChatGPT app (`.app.json`) beside its server, and `codex mcp list` doesn't show the server. So Codex probably needs the app connected in ChatGPT, not `codex mcp login`. Not confirmed.
- Antigravity's plugins were not tried.

Suggested: after a plugin is added, read the servers it brings. For Claude Code offer "Sign in" as for a server; for the others say where to do it. Don't tell the chat to continue before that.

## Changes
None yet.

## Verification
None yet.
