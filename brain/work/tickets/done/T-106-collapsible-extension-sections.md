# T-106: Collapsible sections in the Extensions tab

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-14 · **Closed:** 2026-12-14
- **GitHub Issue:** -

## Summary
On the All tab, Extensions groups its items under a heading per type (MCP servers, Plugins and mods, Skills, ...). With 60+ skills the other sections are far below the fold. Each section can now be collapsed.

## Decision
- `SectionHeader` gets optional `collapsed`, `onToggle` and `controls`: with `onToggle` the title becomes a button with a chevron (`chev-d` open, `chev-r` collapsed), `aria-expanded`, `aria-controls` (dropped while collapsed, since the body is not rendered). Without `onToggle` it is unchanged, so its other 17 users are unaffected. Documented in COMPONENTS.md.
- The collapsed ids are kept in localStorage (`hub.extensions.collapsed`), like Disclosure, so the choice survives a restart. Count stays visible in the header.
- A search never hides its matches: while the search box is non-empty every section shows. Clearing the search restores the folded state.
- Up/Down arrow navigation skips items in folded sections.
- Rejected: collapsing with a type tab other than All (it shows one plain run with no heading); animating the fold (no motion needed, keeps reduced-motion simple).
- Owner note: no mockup was made for this small change (the owner accepted the dev-app screenshots instead, 2026-12-14).

## Changes
`src/ui/SectionHeader.tsx`, `src/extensions/ExtensionsView.tsx`, `brain/design/COMPONENTS.md`. Branch `feat/T-106-collapsible-extension-sections`.

Merged in PR #100.

## Verification
Dev app (`dev:debug`, driven with `cdp.mjs`), dark theme, All tab:
- Real click on a heading folds and unfolds that section; `aria-expanded` and the saved list update; other sections unchanged. Enter on the focused heading toggles.
- Grid and List views both fold. Up/Down from an item skips folded sections.
- Searching "mcp" shows the folded MCP section open with its matches; clearing the search folds it again.
- Not tested: light theme, narrow window, screen reader, folding with the details drawer open on an item in the folded section (the drawer stays open).
- `lint`, `format:check`, `typecheck`, `build`: pass (qa-checker). Code review: fixed the search-hides-matches case, `aria-controls` on a collapsed section, and the localStorage write inside the state updater.
