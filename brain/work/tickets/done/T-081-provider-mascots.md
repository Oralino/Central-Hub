# T-081: Provider mascots for agents

- **Type:** change
- **Status:** done
- **Opened:** 2026-12-12 · **Closed:** 2026-12-13
- **GitHub Issue:** -

## Summary
Agents are rows of text with a provider logo and a status dot. A small round animated creature per provider makes who is working, and in what state, readable at a glance.

## Decision
- **One creature per provider:** Claude Code (with an outfit by model tier: Opus a wizard hat, Sonnet a beret, Haiku a straw hat), Gemini/Antigravity, Ollama, Codex, Strata, FreeLLM; a plain `>_` mark for a shell command (the asset ships, no row uses it yet).
- **Mood follows state:** working (swinging a hammer), waiting or failed (a question mark), happy (done), asleep (idle or queued). Pixel-art strips of twelve frames (each creature has its own frame size, 38 to 70 px wide), drawn in a round 36px avatar at the row's left; `prefers-reduced-motion` shows one still frame.
- **The status dot stays.** The mascot is a second cue, not a replacement: the dot with its word still carries the state, and the mascot adds no blue (running is the hammer plus the dot).
- **Where (in this pull request):** the agent list of a job in the Jobs screen (`AgentPanel`) and Home's team list (`HomeSidePanel`), where the provider logo and status dot were the only cues. In those two rows the mascot replaces the small logo; providers without a creature fall back to their `ProviderMark` in the same round avatar. Rows added by other tickets (a chat's Team row, background tasks) can adopt `MascotAvatar` after they merge; this change does not depend on them.
- **Cost:** 37 PNG strips, about 170 KB, no dependency, no runtime drawing code beyond a CSS sprite animation.
- **Rejected:** a single generic icon; drawing the creatures in code at runtime; a presence dot on the avatar (the row already has a StatusDot).
- The set is original artwork made for this project. Its PNGs carry no metadata.

## Changes
Branch `feat/T-081-mascots`.
- `src/ui/Mascot.tsx` (`MascotAvatar`, `creatureFor`, `Creature`), exports in `src/ui/index.ts`, the `.mascot-*` sprite CSS in `src/styles.css`, `src/assets/mascots/*.png`.
- `src/jobs/AgentPanel.tsx`: each agent row starts with the mascot.
- `src/home/HomeSidePanel.tsx`: each team row starts with the mascot (state idle).
- Docs: `MascotAvatar` in `brain/design/COMPONENTS.md` (image `components/img/MascotAvatar.png`), agent rows in `brain/design/DESIGN.md`.

## Verification
- `npm ci`, `npm run typecheck`, `npm run lint`, `npm run format:check`, `npm run build` pass; `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` and `cargo test` pass (Rust untouched).
- Frontend dev mock in a browser (1440 wide): the Jobs agent list with running, done and idle agents across Claude Code (three tiers), Antigravity, Strata, Ollama and FreeLLM, and Home's default team. Screenshots in `brain/work/tickets/shots/T-081/`.
- Not checked in the packaged app (`tauri build`) or in the light theme; reduced motion was not exercised in a browser (the CSS turns the animation off).
