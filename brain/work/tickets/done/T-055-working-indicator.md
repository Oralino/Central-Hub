# T-055: Working indicator above the chatbox

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-12 · **Closed:** 2026-12-12
- **GitHub Issue:** -
- **PR:** #35 (`23e00a1`, merged `053472c`)

## Summary
After sending a message there is no quick way to tell the AI is still thinking. Add a small "Working…" indicator above the chatbox, the way Claude and Antigravity do.

## Decision
Owner reviewed the mockup (`brain/design/mockups/11-working-indicator.html`) and chose Variant B on 2026-12-12: a small spinner, the text "Working…" and the elapsed time in mono, directly above the composer, shown only while a reply is running. Variants A and C were rejected at review. The indicator reuses the existing `Spinner` from `src/ui/` (already handles `prefers-reduced-motion`) and the elapsed-time pattern from `RunningTimer`; it is `role="status"` and does not replace the header Running badge, Stop button or token counter.

## Changes
- `src/components/ChatView.tsx`: indicator row above the composer card.
- `brain/design/mockups/11-working-indicator.html`: the mockup the owner approved.
- Branch: `feat/T-055-working-indicator`.

## Verification
- `npm run typecheck`: pass
- `npm run lint`: pass
- `npx prettier --check src/components/ChatView.tsx`: pass (scoped; the tree has unrelated T-053 changes)
- Lead read the diff: 22 lines, one file, under the review threshold. Tokens only, 11px minimum, `role="status"`, reduced motion handled by `Spinner`.