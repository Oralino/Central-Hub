# T-159: A calmer Extensions tab

- **Type:** change
- **Status:** done
- **Opened:** 2026-12-24, **Closed:** 2026-12-24 (PR #151)
- **GitHub Issue:** -

## Summary
Redesign the Extensions tab in the style of the new Usage tab (T-157): the answer first, one column of rows between hairlines, details that open in place.

## Research
- Extension menus with many items get complaints about extra scrolling and information people don't need: [Chromium](https://groups.google.com/a/chromium.org/g/chromium-extensions/c/S0UhJoVKof0), [Vivaldi](https://forum.vivaldi.net/post/339874).
- Chrome's card-style bookmarks manager was disliked, and Google added a list view: [Computerworld](https://www.computerworld.com/article/1364190/chrome-users-roast-google-on-spit-of-hate-over-revamped-bookmarks-manager.html).
- VS Code moved extensions that need attention to the top: [release 1.72](https://code.visualstudio.com/updates/v1_72).
- People want a quick on/off for MCP servers, mostly to save context: [Claude Code](https://claudeissues.com/issue/1774-feature-request-enable-quick-toggle-for-mcp-servers), [Cursor](https://forum.cursor.com/t/quick-mcp-toggle-from-chat/156596).
- Android advises 10 to 15 items on a settings screen, groups with a heading and divider, and switches: [guidelines](https://source.android.com/docs/core/settings/settings-guidelines).

## Decision
Approved by the owner on 2026-12-24 from the interactive mockup [extensions-redesign.html](../../../design/mockups/extensions-redesign.html).
- **Answer first:** how many extensions are on, with the ones that are off as links; files the scan couldn't read come before that.
- **Rows only:** the grid, the Grid/List switch and the drawer are gone. Details open in place (`ExpandRow`, which gained a slot for the switch).
- **Five rows, then "Show more"**, per type. A section of six shows all six: a button that reveals one row saves nothing.
- **Items that come with a plugin sit inside that plugin.** The mockup showed this for skills; it also covers its agents and MCP servers. A button or a search shows them in their own section. An item whose plugin isn't listed is never hidden.
- **Unchanged:** preview, backup and Undo for every write, masked secrets, sharing, folded sections, `/` and the arrow keys. No Rust change.
- Rejected: cards and two columns (too bloated, from T-157).

## Changes
Branch `feat/T-159-extensions-redesign`, PR #151, commits `c7bf759` (code) and `28429b6` (docs).
- `src/extensions/`: `ExtensionsView` and `ExtensionRow` rewritten; new `list.ts` (filters, tested), `Verdict`, `ExtensionDetails`; `ExtensionCard` and `DetailsPanel` removed; three middle dots removed and the folder added to the ESLint rule (T-158).
- `src/ui/`: `ExpandRow` (`trailing`, `itemId`), `Segmented` (`provider`), `ProviderLogo`.
- `DESIGN.md`, `COMPONENTS.md`.

## Verification
- Typecheck, lint, format check, build and 161 frontend tests (4 new) pass. No Rust change, so cargo was not run.
- **Dev app over the debug port, with the owner's real extensions (103):** a click at the row's end opens it, Esc closes it and keeps focus; the switch opens the preview without opening the row, and Esc cancels it; `/`, search, arrow keys, Clear filters, folding, "Show more", plugin items and the links at the top work; the edit form and Backups open and close. The Usage tab's plan rows still open.
- Looked at 2752 x 1130, 1280 x 800 (dark and light) and 900 x 700.
- **Review** (Codex, read-only, one follow-up): one finding, six rows without "Show more", kept on purpose. QA searches clean.
- **Not tested:** saving a change and Undo, and the sharing switches, because they would change the owner's real setup (that code path is unchanged); the unreadable-file and empty states were only seen in the mockup. No screenshots here: the test data was private.
