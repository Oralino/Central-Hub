# T-212: Discover extensions in the Extensions tab

- **Type:** feature
- **Status:** in progress (approved by the owner 2026-12-29 as phase 2 of [T-211](T-211-find-extensions.md); built and tested, waiting for its pull request)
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

6. **Community rows show the publisher's domain** ("From linear.app"), not "Publisher checked": a confirmed domain says who published it, not that the named service did.

Left out from the mockup: the "Also as a plugin" link in an open row. Search lists the plugins right below instead.

## Phone
Discover works in the phone's Extensions screen (checked at 360 px in the browser mock). Adding asks for the fingerprint, as before. Browsing, searching and previews don't. Sign-in stays on the PC.

## Known limits
- Updates cover servers with a fixed version whose package is in GitHub's list. Plugins update through their own tool.
- Antigravity's and Codex's lists are as fresh as those apps keep them. A tool that never made its list shows no plugins.
- The Backups dialog doesn't list Codex's backups yet.

## Changes
Branch `feat/T-212-discover`, on top of T-211. New: `src-tauri/src/extensions/{discover,pasted,plugins}.rs`, `src/extensions/{DiscoverView,AddOwnDialog,SignInNotes}.tsx`, `src/extensions/discover.ts`. Changed: the catalogue, the Codex and config writers, the scanner, the review dialog, the Extensions tab, Settings, the phone policy. Gemini Neon wrote the screens; the lead wrote the Rust side and revised the screens.

## Verification (2026-12-29)
Dev app through the debug port, on the real lists (1,891 entries: 1,380 servers, 511 plugins):
- Browse, search, open a row by keyboard, community search for "linear".
- A pasted command was added to all three tools at an old version. Each was offered the update: one was taken through the button and preview, two through the same commands. Then removed.
- A pasted JSON with a (fake) key: the review masked it, and it was nowhere else on the page. Another pasted server was added through the page itself, then removed.
- A plugin was installed and uninstalled in each tool; Codex's was also turned off and on.
- An Antigravity chat asked for Linear suggested its official Linear plugin (not added; chat archived).
- The community switch saves both ways.
- Afterwards the Codex and Antigravity configs were byte for byte as before, and Claude Code's servers and settings the same.

Not tested: a real phone, light theme for Discover, the sign-in reminder after adding from Discover, a real chat with community results on (a unit test covers it), adding a plugin from a chat card.

Checks: `cargo fmt`, clippy, `cargo test` (1278), `npm run lint`, `format:check`, `npm test`, `npm run build`: all pass. Review and QA by GPT-6-Luna: words after an address are now refused, not dropped; `add-json` with flags reads the right name; a version update stays inside its own server. Fixes re-checked.

Screenshots: [Discover](../img/T-212-discover.png), [open row](../img/T-212-open-row.png), [pasted](../img/T-212-paste-review.png), [update](../img/T-212-update.png), [setting](../img/T-212-setting.png), [phone](../img/T-212-phone.png).
