# T-036: Composer controls push Send out of the box when the sidebar is wide

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-11 · **Closed:** 2026-12-11
- **GitHub Issue:** -

## Summary
When the owner drags the sidebar wider (T-022), the new-chat composer's control row (model, thinking, permission, folder pickers and Send) gets wider than the reply box. Send sits outside the box's right edge, or off the screen.

## Cause
`Button` puts `shrink-0` on every button (`src/ui/Button.tsx`). `MenuButton` added `min-w-0` and a truncating label, but kept `shrink-0`, so the pickers never shrank. Measured at a 1000 px window with a 420 px sidebar: the row needed 571 px in a 506 px box.

## Decision
`MenuButton` overrides it with `shrink!` (Tailwind v4 important). Picker labels now truncate with "…" before anything leaves the box, and the full name stays in each picker's `aria-label`. Button's leading icon gets `shrink-0`, so a shrinking button never squashes it. Rejected: wrapping the row onto two lines, which makes the composer jump in height as the sidebar moves.

## Changes
- `src/ui/Menu.tsx` (`MenuButton` class), `src/ui/Button.tsx` (icon `shrink-0`). Branch `feat/T-033-local-api-picker`, PR [#19](https://github.com/Oralino/Central-Hub/pull/19) (merged as `d8921c8`).

## Verification
- Dev UI (mock data), 1000×700 window, 420 px sidebar. Before: the row's scroll width was 571 px against 506 px of space, and Send was off the screen. After: 506 against 506, the labels truncate, and Send sits inside the box. `npm run typecheck`, `npm run lint` and Prettier are clean.
