# T-212: Discover extensions in the Extensions tab

- **Type:** feature
- **Status:** done (phase 2 of [T-211](T-211-find-extensions.md))
- **Opened:** 2026-12-29, **Closed:** 2026-12-29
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

7. **A new server on this PC is started once after it is added,** before the chat goes on. Tested with an empty download cache, Codex answered without the server even with T-211's longer start limit. If it doesn't start, the dialog says why, and the chat isn't told to continue.

Left out from the mockup: the "Also as a plugin" link in an open row. Search lists the plugins right below instead.

## Phone
Discover works in the phone's Extensions screen (checked at 360 px in the browser mock). Adding asks for the fingerprint, as before. Browsing, searching and previews don't. Sign-in stays on the PC.

## Known limits
- Updates cover servers with a fixed version whose package is in GitHub's list. Plugins update through their own tool.
- Antigravity's and Codex's lists are as fresh as those apps keep them. A tool that never made its list shows no plugins.
- The Backups dialog doesn't list Codex's backups yet.

## Changes
Pull request [#183](https://github.com/Oralino/Central-Hub/pull/183). Commits: `961c481` ticket, `089749e` Discover, community search and updates, `3e5facd` start a new server once.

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

Second round, for what was left untested here and in T-211:
- **Sign-in reminder:** after adding Todoist from Discover to Codex and Antigravity and skipping the sign-in, both reminders showed and could be dismissed.
- **Plugin from a chat card:** added in an Antigravity chat, which then carried on by itself.
- **Community results in a chat:** with the switch on, a Claude Code chat suggested Linear's own server.
- **Background work:** adding while a background command ran left it running, with a note instead of a new message.
- **A server with a key** (fake): it arrived in all three tools, and no preview held it.
- **Cold start in Codex:** failed first, see decision 7. With the first start, Codex used the server in its next reply; the download took 8 s.
- **A server that can't start,** and Skip while one starts: the reason shows, and no process stays behind.
- **Local model** (`qwen38-27b-64k` on Ollama, Claude Code engine): called an added server and suggested an extension.
- **Light theme:** Discover and Add your own, in the browser mock.
- **Phone:** a paired test phone against the real phone server in a unit test: browsing and previews pass, adding needs the fingerprint for that preview, starting and signing in are refused.

All of it was removed again: configs as before, 8 chats archived.

Third round, plugins added from the card of a chat (Sonnet and GPT-6-Luna, Low, four scratch chats):
- **Claude Code, playground:** the chat carried on by itself and used the plugin's skill.
- **Codex, Build Web Data Visualization:** the chat carried on, but first used Codex's built-in visualize skill. Asked for the plugin's skill by name, it searched the plugin folder and followed it. So the plugin works, but Codex doesn't always pick it.
- **Linear in both:** added, but not usable without a sign-in that Central didn't offer. Fixed in [T-214](T-214-plugin-sign-in.md). Notion and Slack were not tried.
- Plugins uninstalled, chats archived, configs and servers as before.

The owner's phone was tested on 2026-12-29 against the dev app, see [T-214](T-214-plugin-sign-in.md).

Still not tested, because it needs the owner: Antigravity's own sign-in, and finishing a sign-in for Codex (it was started and cancelled).

Checks: `cargo fmt`, clippy, `cargo test` (1283), `npm run lint`, `format:check`, `npm test`, `npm run build`: all pass. Review and QA by GPT-6-Luna: words after an address are now refused, not dropped; `add-json` with flags reads the right name; a version update stays inside its own server. Fixes re-checked. The first start had its own review: a skip now belongs to one attempt, so it can't get lost or hit the next.

Screenshots: [Discover](../img/T-212-discover.png), [open row](../img/T-212-open-row.png), [pasted](../img/T-212-paste-review.png), [update](../img/T-212-update.png), [setting](../img/T-212-setting.png), [phone](../img/T-212-phone.png).
