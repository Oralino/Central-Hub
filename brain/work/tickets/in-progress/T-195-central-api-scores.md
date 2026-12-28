# T-195: Central API: one model that picks the best one

- **Type:** feature
- **Status:** in progress
- **Opened:** 2026-12-27, **Closed:** -
- **GitHub Issue:** -

## Summary
The combined model of the API providers (T-193, so far "Auto") gets a name, Central API, and picks the model with the best score that can answer, not just the first of a list.

## Decision
- **Name** (owner, 2026-12-27): **Central API**, with the app's logo. Only the label changes: the id stays source `router`, model `auto`, so saved chats and members go on.
- **Model menu** ([mockup](../../../design/mockups/central-api-menu.png)): one entry in the API tab. Clicking its name picks it; its arrow opens the providers inside it, each opening to its models. Anthropic API and OpenAI API stay entries of their own.
- **The page and its sidebar row are called Central API too** (owner, 2026-12-27), so the tab with the scores is "Routing".
- **Tab "Routing"** instead of "Auto order" ([mockup](../../../design/mockups/central-api-scores.png)): Best (default), Fastest, My order. My order is the list as it was.
- **Score** (owner agreed): quality 50%, reliability 30%, speed 20%; Fastest: 15, 25, 60. Multiplied by a quota factor that falls evenly from 1 at 20% left to 0.5 at none. FreeLLMAPI (3 parts, 25% quality) and OmniRoute (16 parts, about 11% quality) were compared from their docs; no code taken.
- **Quality:** Artificial Analysis indexes that OpenRouter's public model list carries, read once a day without a key; the coding agent index for requests with tools, else the intelligence index; as a share of the best listed model. Those tests cover only the newest models (4 of the owner's 34), so a model without them uses its Design Arena rating from the same list (votes on what it built), put on the same scale by a line through the models that have both. Without one: 0.2, so an unknown model doesn't beat a tested one by chance.
- **Reliability and speed:** the owner's own requests of the last 7 days, half weight every 2 days, kept in `<app data>/api-scores.json`. A timeout, 5xx, rejection or empty answer is a failure; out of quota, a refused key, a request that is too large and a stopped reply are not. Unmeasured models start in the middle.
- **Takes part** (Best, Fastest): every switched-on model of a switched-on provider with a usable key. Left out per request: resting, at a limit, no tools when needed, or too small for the conversation (listed window, or a size it refused before). At most 8 tries.
- **A silent model is given up** after 45 seconds without a first word (3 minutes for an answer that isn't streamed), when another one can still answer, and rests 10 minutes. Google's models took a request and said nothing for over two minutes, which looked like a chat that never answers. 45 seconds, because thinking models on Google's free tier often need 15 to 30; the last model left, and one picked by name, keep the old limit of 5 minutes. Rejected: the usual 30 seconds' rest after an error, as an agent sends a request per step and would wait again on almost each.
- **"Not in this plan":** Google answers 429 with `limit: 0` in its sentence and leaves the number out of the details. Such a model is skipped for 7 days, then asked again.
- **A model shows as working only once it answered itself**, not when its key works.
- **A conversation stays on its model** for 2 hours until that fails or is out; recognised by a hash of its first message, in memory. One new conversation in ten tries an unmeasured model whose score is within 0.15 of the best.

### Commands
- `api_ranking() -> { mode: "best"|"fastest"|"order", rows: [{ entryId, entryName, model, quality: number|null, reliability: number|null, speed: number|null, quotaLeft: number|null, score, state, detail, retryAt, next }], qualityAt: number|null }`: shares are 0 to 1, null when not known or not measured; rows that can answer first, best score first, then the others. In `order` mode `rows` is empty and the Auto list of `api_providers` counts.
- `set_api_routing({ mode })`. Phone: ranking yes, mode desktop only.

## Changes
Branch `feat/T-193-routers`. `routing/score.rs` (new) and its wiring in `route.rs`, `relay.rs`, `commands.rs`; `relay.rs` gives up a silent model, `health.rs` rests it, `quota.rs` reads Google's zero limits; `src/providers/` (`CentralApiView.tsx` new), `ModelControl.tsx`, labels. Commits `cb41be0`, `099e1ed`, `c6b8f77` and the one that adds this line.

## Verification
- **The chat that never answered (dev app, real Google key):** repeated with logging. Neon and Carbon: `limit: 0`. Hydrogen took the request and sent nothing for over two minutes. After the fix the same chat read the file and answered in 18 s, and Neon and Carbon say "Not in this plan."
- **My order** with Neon, Hydrogen, Helium: Neon passed over, Hydrogen given up after 45 s, Helium answered. The first version rested Hydrogen for 30 s only and the next step waited again, hence the 10 minutes.
- **Fastest:** a plain chat answered (33 s; Google was overloaded).
- **As a reviewer:** a chat on Central API started a Central API reviewer, which found the bug in `calc.py`. Four 503s and four silent models were passed over on the way; the first step took 2 min 24 s because of them.
- **Build job** with Central API as lead and worker: planned, written, tested and merged into the job's branch. Its review step refuses Central API as reviewer of a Central API writer, as both are the model `auto` (existing rule: the reviewer must be another model); skipped there.
- **Routing tab, real clicks:** the three modes; no empty state in between.
- **Review** (Gemini Hydrogen, Rust and UI) and a follow-up on the fixes. Fixed: a stopped reply counted as a success, dated model names missed their score, the tab showed "No models ready" while changing the mode, a late load or a late error could bring back the old mode. Left: a size a model refused is remembered until a restart; the locks in `ranked`; the table below 1000 px, the window's minimum.
- **Checks:** cargo test, clippy, fmt, typecheck, lint, format, npm test, build.
- **Not tested:** several keys on one provider, dragging the order, the phone, a real daily limit running out, OpenRouter's `GET /key`, light theme, the packaged app.
- **Phone:** the ranking can be read, changing the mode is desktop only (`phone/policy.rs`); the page itself has no phone version yet, as keys and routing are set up at the PC.
