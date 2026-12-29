# T-212: Discover extensions in the Extensions tab

- **Type:** feature
- **Status:** in progress (approved by the owner 2026-12-29 as phase 2 of [T-211](T-211-find-extensions.md))
- **Opened:** 2026-12-29, **Closed:** -
- **GitHub Issue:** -

## Summary
Phase 1 finds extensions from a chat. This adds browsing: Installed and Discover in the Extensions tab, plugins for all three tools, community search, "Add your own" from a pasted link, command or JSON, and updates with a preview.

Mockup (approved): [picture](../../../design/mockups/find-extensions-proposal-v2.png), sections 3 and 4.

## Findings (2026-12-29)
- `codex plugin list --available` still hangs past 60 s, but Codex keeps its official list on disk: `~/.codex/.tmp/plugins/.agents/plugins/marketplace.json` (65, marketplace `openai-curated`). Antigravity does too: `~/.gemini/antigravity/cache/marketplaces/*/marketplace.json` (28 official, 102 partners). Claude Code's has 316.
- The open MCP Registry has Linear's own server under its confirmed domain (`app.linear/linear`), beside many third-party ones.

## Decision
1. **One list for browsing and for chats:** plugins of all three tools join the phase 1 catalogue.
2. **Community search runs only when asked:** a button in Discover; in chats behind a switch that is off by default. It sends the search words to the open MCP Registry, and says so.
3. **Labels:** "Publisher checked" (confirmed web domain) and "Reviewed" as before; every other community entry and everything pasted is "Not reviewed".
4. **Pasted text is read in Rust** into the same kind of entry and goes through the same review screen. Pasted keys fill the form and are not kept.
5. **Updates are never automatic:** a server with a fixed version offers the catalogue's newer one, as a config change with a preview.

## Changes
Branch `feat/T-212-discover`, on top of T-211.

## Verification
To do.
