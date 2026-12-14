# T-080: Chat panel as one Context card and a list of lines

- **Type:** change
- **Status:** done
- **Opened:** 2026-12-12 · **Closed:** 2026-12-13
- **GitHub Issue:** -
- **Relates to:** T-072 (the live chat context panel). This change restyles the rows the chat panel has on `main` today (This computer, Context, Project, Team); it does not depend on T-072 or on any other open pull request. If other rows merge first (they use `Disclosure`), converting them is a one-line follow-up each.

## Summary
When every section of the panel sits in its own rounded box, an empty "Idle" team weighs as much as the Context meter and nothing leads the eye. One card for what a person watches (Context), and one line per row for the rest.

## Decision
- **Context:** the one raised card. Closed it shows only the share of the window used (large, tabular figures, neutral ink, warning from 75%, danger from 90%) and one thin neutral bar. While the window is unknown (0) it shows the tokens used and no percentage. Opened it adds the split of the window, its parts with shares and the free space, the cache note, the plan limits and, behind a divider, the actions (Reset with handoff, and the more menu with Compact chat, View handoff, Refresh). It still opens by itself at 75%.
- **The rest:** `LedgerRow`, a new kit component (`src/ui/Inspector.tsx`): icon, label, a short value, a hairline above, a chevron. Content opens in place behind a thin rule at the left, with no card. Project (no content) and Team (one sentence of help) are lines.
- **Stays a card:** This computer, because it carries live Load and Unload controls and a status dot.
- **Rejected:** a card per section (the previous look); tabs for the sections.
- Mockup: `brain/design/mockups/activity-ledger-proposal.html` in the proposal pull request #57.

## Changes
Branch `feat/T-080-activity-lines`. This replaces the previous look of today's rows (each a `Disclosure` box).
- `LedgerRow` in `src/ui/Inspector.tsx`, exported from `src/ui/index.ts`, documented in COMPONENTS.md with an image.
- `ChatContextCard` rewritten as the card above. Data is unchanged: the window is split into the two parts the hub reads today (System and tools, Messages) in neutral inks, since the accent is for running. Plan limits come from the existing `getProviderQuotas` call. The composer's dialog (`ChatContextDialog`, `ChatContextBody`) is untouched.
- `ChatContext` (Project, Team) rewritten with `LedgerRow`; the Team empty-state box became one sentence under the line. DESIGN.md panel section updated.
- No Rust or data changes.

## Verification
- `npm ci`, `typecheck`, `lint`, `format:check`, `build`; `cargo fmt --check`, `clippy -D warnings`, `cargo test`.
- Frontend dev mock in a browser: closed card, opened card (split, parts, free space, cache note, plan limits, actions), a line opened, hover and pointer cursor, the narrowest window that shows the panel. Screenshots in `brain/work/tickets/shots/T-080/`.
- Not seen: This computer (needs a local model), and the warning and danger states.
