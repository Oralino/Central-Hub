# T-080: Activity panel as one Context card and a list of lines

- **Type:** change (design proposal)
- **Status:** proposal, waiting for the owner's decision
- **Opened:** 2026-12-12 · **Closed:** -
- **GitHub Issue:** -
- **Relates to:** T-072 (the live chat context panel). This proposes a look for the same rows; the rows and their data are T-072's.

## Summary
When every section of the panel sits in its own rounded box, an empty "No plan in this chat yet" weighs as much as the Context meter and nothing leads the eye. Proposal: one card for what a person watches (Context), and one line per row for the rest.

## Decision (for the owner)
- **Where it runs:** folder, branch and the CLAUDE, AGENTS and GEMINI file dots as plain lines, with no box and no label.
- **Context:** the one raised card, with a large share, one thin bar, and a list of its parts when opened (coloured split, shares, cache note, plan limits, actions). The meter shows the tokens used until the model's window is known.
- **The rest** (Connectors, Plan, Outputs, Changes, Team, Steps, Background): one line each, split by hairlines, with a short value ("None", "2 of 5", "+42 -7", "1 running"). A line with content opens in place behind a thin rule at the left, with no card. Changes opens its file list in a dialog.
- **Live:** only something running now (a background task) gets a tinted card, so the accent still means running. A plan bar is warning-coloured while under way and success-coloured when done; a step left "in progress" with nothing running shows as unfinished, not spinning.
- **Rejected:** a card per section (the current look); tabs for the sections.
- Mockup: `brain/design/mockups/activity-ledger-proposal.html`. Screenshots in `shots/T-080/`.

## Changes (after approval)
`LedgerRow` in `ui/Inspector.tsx`, and the rows of the panel rewritten to use it. No data or Rust changes.

## Verification
- Built and used in the owner's private build; checked in the browser dev build (empty chat, working chat, narrow panel, a plan that never finishes).
