# T-053: Collapsible rows in the context panel

- **Type:** change
- **Status:** in progress
- **Opened:** 2026-12-12 · **Closed:** -
- **GitHub Issue:** -

## Summary
The right-hand context panel stacked the full "This computer" card, the full "Context" card, then Project and Team, all open. Each new section made it longer. Goal: keep every section reachable but one line tall until the owner opens it.

## Decision
Owner approved a mockup on 2026-12-12: each section becomes a summary row that opens in place, like Claude's side panels.
- New `Disclosure` component in `src/ui/` (COMPONENTS.md "Disclosure"). Open state is kept per section in localStorage; several rows can be open at once.
- **This computer:** the closed row keeps the model, its memory need and whether it fits ("qwen38-27b-64k · 11.5 GB · fits"), owner request. Open, the fit sentence comes first, then the Load switch, hardware line and the free memory bars. A model that may not fit turns the summary warning-coloured and opens the row by itself.
- **Context:** the closed row shows the share of the window used. It opens by itself at 75%, where Reset with handoff turns primary. Reset stays the one button; Compact chat, View handoff and Refresh move into a "more" menu.
- **Project and Team:** rows with "None" and "Idle" until the context work lands.
- Rejected: tabs (hide each other's numbers), one-open-at-a-time accordion (owner may want Context and This computer side by side), and a hide-the-whole-panel button (not asked for; can come later).

## Changes
- `src/ui/Disclosure.tsx` (new), `src/ui/index.ts`
- `src/components/ThisComputerCard.tsx`, `src/components/ChatContextCard.tsx`, `src/components/ContextPanel.tsx`, `src/App.tsx`
- `brain/design/COMPONENTS.md` (Disclosure entry and image)
- Branch `feat/T-053-collapsible-context-panel`

## Verification
- `npm run typecheck`, `npm run lint`, `npm run format:check`, `npm run build` pass.
- Vite dev mock at 1400px: the Ollama chat's rows render; This computer opened by itself on a 16 GB model marked "may not fit"; Context opened and closed by click and showed meter, breakdown, Reset and the more menu; no console errors.
