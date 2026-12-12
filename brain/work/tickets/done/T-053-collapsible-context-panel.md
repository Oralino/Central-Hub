# T-053: Collapsible rows in the context panel

- **Type:** change
- **Status:** done
- **Opened:** 2026-12-12 · **Closed:** 2026-12-12
- **GitHub Issue:** -

## Summary
The right-hand context panel stacked the full "This computer" card, the full "Context" card, then Project and Team, all open. Each new section made it longer. Goal: keep every section reachable but one line tall until the owner opens it.

## Decision
Owner approved a mockup on 2026-12-12: each section becomes a summary row that opens in place, like Claude's side panels.
- New `Disclosure` component in `src/ui/` (COMPONENTS.md "Disclosure"). Open state is kept per section in localStorage; several rows can be open at once.
- **This computer:** built to match the owner mockup exactly (owner, 2026-12-12). Closed: the model name only (owner, 2026-12-12) and a load-state dot (green loaded, pulsing blue changing, hollow not loaded; the word is its tooltip). Open: the fit sentence, Graphics memory and RAM bars as in use / total, and a Load model / Unload model button in place of the toggle. A model that may not fit opens the row by itself.
- **Context:** the closed row shows a small ring and the share of the window used. Open: tokens used of the window, the meter and a one-line breakdown in the mockup's order, "System and tools 19.8k · Messages 28.4k" (the hub reads no separate tools figure; the composer dialog keeps the full breakdown). It opens by itself at 75%, where Reset with handoff turns primary. Reset stays the one button; Compact chat, View handoff and Refresh move into a "more" menu.
- **Project and Team:** rows with "None" and "Idle" until the context work lands.
- Rejected: tabs (hide each other's numbers), one-open-at-a-time accordion (owner may want Context and This computer side by side), and a hide-the-whole-panel button (not asked for; can come later).

## Changes
- `src/ui/Disclosure.tsx` (new), `src/ui/index.ts`
- `src/components/ThisComputerCard.tsx`, `src/components/ChatContextCard.tsx`, `src/components/ContextPanel.tsx`, `src/App.tsx`
- `brain/design/COMPONENTS.md` (Disclosure entry and image)
- Branch `feat/T-053-collapsible-context-panel`, PR #32 (https://github.com/Oralino/Central-Hub/pull/32), merged as `6614a07`
- `de1056c` feat: collapsible rows in the context panel (T-053)
- `139094e` feat: show the local model's load state on the closed This computer row (T-053)
- `817793b` feat: show only the model name on the closed This computer row (T-053)
- `941f781` feat: match the context panel rows to the approved mockup (T-053)
- `4e56bdd` feat: model name only on This computer, mockup-order context breakdown (T-053)
- `7fc3ab6` feat: tooltip on the model name, refresh Disclosure reference image (T-053)

## Verification
- `npm run typecheck`, `npm run lint`, `npm run format:check`, `npm run build` pass.
- CI `check` passed on PR #32 (3m27s). Owner tested the live Tauri dev app.
- Vite dev mock at 1400px: the Ollama chat's rows render; This computer opened by itself on a 16 GB model marked "may not fit"; Context opened and closed by click and showed meter, breakdown, Reset and the more menu; no console errors.
