# T-103: Extensions tab redesign: cards, type tabs and a details drawer

- **Type:** change
- **Status:** done
- **Opened:** 2026-12-14 · **Closed:** 2026-12-14
- **GitHub Issue:** -

## Summary
The Extensions tab looked dated: two rows of chips, a dense list and a 240 px details column. Redesigned from the owner-approved mockup `brain/design/mockups/extensions-redesign-proposal.html`.

## Decision
- One search box (`/` focuses it), the tools as logo chips (`ProviderMark`), a Grid / List switch and a row of type tabs with counts (new `Tabs` component, spec in COMPONENTS.md).
- Grid cards: kind icon, name, two lines of description, source chip, an on/off switch, "+N shared" and "Off" badges, "Read-only" badge for connectors and items inside a plugin. The "All" tab is grouped under a heading per type. The list view keeps the dense scan and gains the same switch.
- The details column becomes a drawer over the right side (path, provides, hub sharing as switches, Edit, Show in folder, Remove / Uninstall). Esc, the close button or a click outside closes it.
- Unchanged on purpose: every write still goes through the preview dialog with a backup first and Undo; sharing with hub agents saves without a preview; same data and commands (no Rust change).
- Rejected: a separate Add menu with a plugin installer (no installer exists in the app); the mockup's Light/Dark switch (the app has its own).

## Changes
`src/extensions/ExtensionsView.tsx`, `ExtensionCard.tsx` (new), `ExtensionRow.tsx`, `DetailsPanel.tsx`; `src/ui/Tabs.tsx` (new), `src/ui/index.ts`; `src/styles.css` (drawer slide-in, off with reduced motion); `brain/design/COMPONENTS.md`; the mockup. Branch `feat/T-103-extensions-redesign`. PR: filled in when opened.

Merged in PR #97.

## Verification
Dev app with the debug port against the real inventory (103 extensions): cards and groups, the drawer, a switch opening the preview of the real `~/.claude.json` change (cancelled, nothing written), search with highlight and counts, list view. `npm run lint`, `format:check`, `typecheck`, `build` pass. `code-reviewer` and `qa-checker` ran on the commit; fixed from the review: arrow keys move focus along the grouped order (Enter or a click opens the drawer; the first version opened it on every arrow and the drawer then took focus, caught in testing), no click-away layer (it swallowed the first click on the header), `/` and Esc ignored behind dialogs and menus, a card switch no longer opens the drawer, switch labels no longer repeat the state, focus moves into the drawer and back to the card on close, tab panel semantics on the list. Each fix was then tested in the dev app with real key presses and clicks over the debug port: arrows across the MCP / Plugins boundary, first click on search with the drawer open, Esc with a row menu open (menu closes first, then the drawer), focus into and back out of the drawer, and the accessible names and states of the switch, card button, tab, tab panel and drawer. Not checked: light theme, narrow window, screenshots for the PR (owner to attach).

## Also in this PR
- **Reply fold open while running:** the "Steps so far" row (`src/ui/ReplyFold.tsx`) was closed by default while a reply ran, against its own spec in COMPONENTS.md ("Running: open"). It now opens by default while the reply runs, so the steps can be read as they come; it still folds to "Worked for …" when the reply ends. Checked in the browser dev mock (open while "Thinking…" and "Steps so far", closed after the reply).
- **Usage listener in the browser mock (T-102 follow-up):** `onClaudeQuotaUpdated` rejected without a Tauri runtime and logged an unhandled error in the browser mock; it now ignores that.
- **Verification rule and debug-port tooling (owner request, 2026-12-14):** CLAUDE.md now requires, for every bug fix and feature, a dev-app test through the debug port plus a `qa-checker` and a `code-reviewer` run (section "Verification"). Added `npm run dev:debug` (dev app with WebView2 debug port 9223 and its own profile) and `scripts/cdp/cdp.mjs` (eval, click, key, text, shot, ax) with a README. Tested against the running app: every command, the failure paths (no app, bad arguments, a reload mid-call, a missing element), and killing the launcher's process tree (app, cargo and the port all gone). QA found nothing; the review found the tool could hang without a timeout, fail silently with no app, miss page errors after non-eval commands and leave processes behind, plus gaps in the rule's wording; all fixed. Not tested: Ctrl-C in a real terminal (the signal handler), and sending character keys such as `/` as key presses (not possible over this port; documented, `text` and `eval` cover it).
