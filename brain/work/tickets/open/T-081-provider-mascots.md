# T-081: Provider mascots for agents and tasks

- **Type:** change
- **Status:** open, with a pull request that works on today's `main`
- **Opened:** 2026-12-12 · **Closed:** -
- **GitHub Issue:** -

## Summary
Agents and background tasks are rows of text and a status dot. Proposal: a small round animated creature per provider, so who is working is readable at a glance, and a plain moving mark for a command.

## Decision
- **One creature per provider:** Claude Code (with an outfit by model tier: Opus a wizard hat, Sonnet a beret, Haiku a straw hat), Gemini/Antigravity, Ollama, Codex, Strata, FreeLLM; a `>_` mark for a shell command.
- **Mood follows state:** working (swinging a hammer), waiting (reviewing), happy (done), asleep (idle). Pixel-art strips, 64 px frames, drawn in a round avatar at the row's left; `prefers-reduced-motion` shows one still frame.
- **Where (in this pull request):** the agents of a job in the Jobs screen's agent list and in Home's team list, where they have only a status dot today. Rows added by other tickets (background tasks, a chat's Team) can use the same `MascotAvatar` once they merge.
- **Cost:** 240 KB of PNG strips, no dependency, no runtime drawing code beyond a CSS sprite animation.
- **Rejected:** a single generic icon; drawing them in code at runtime.
- The set is original artwork made for this project. Mockup states and the sheet are in `side-panel-proposal.html` and `shots/T-081/`.

## Changes
Branch `feat/T-081-mascots`. `src/ui/Mascot.tsx` (`MascotAvatar`, `creatureFor`), `src/assets/mascots/*.png`, `ui/index.ts`, the Team and Background rows.

## Verification
- Used in a private build; checked in the browser dev build with each creature in each mood.
