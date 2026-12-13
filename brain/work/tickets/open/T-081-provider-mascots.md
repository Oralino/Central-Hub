# T-081: Provider mascots for agents and tasks

- **Type:** change (design proposal)
- **Status:** proposal, waiting for the owner's decision
- **Opened:** 2026-12-12 · **Closed:** -
- **GitHub Issue:** -

## Summary
Agents and background tasks are rows of text and a status dot. Proposal: a small round animated creature per provider, so who is working is readable at a glance, and a plain moving mark for a command.

## Decision (for the owner)
- **One creature per provider:** Claude Code (with an outfit by model tier: Opus a wizard hat, Sonnet a beret, Haiku a straw hat), Gemini/Antigravity, Ollama, Codex, Strata, FreeLLM; a `>_` mark for a shell command.
- **Mood follows state:** working (swinging a hammer), waiting (reviewing), happy (done), asleep (idle). Pixel-art strips, 64 px frames, drawn in a round avatar at the row's left; `prefers-reduced-motion` shows one still frame.
- **Where:** the Team rows, the Background task rows and the plan's current step; nowhere else.
- **Cost:** 240 KB of PNG strips, no dependency, no runtime drawing code beyond a CSS sprite animation.
- **Rejected:** a single generic icon; drawing them in code at runtime.
- The set is original artwork made for this project. Mockup states and the sheet are in `side-panel-proposal.html` and `shots/T-081/`.

## Changes (after approval)
`src/ui/Mascot.tsx` (`MascotAvatar`, `creatureFor`), `src/assets/mascots/*.png`, `ui/index.ts`, the Team and Background rows.

## Verification
- Used in the owner's private build; checked in the browser dev build with each creature in each mood.
