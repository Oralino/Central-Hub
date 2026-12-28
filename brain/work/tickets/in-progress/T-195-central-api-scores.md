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
- **A conversation stays on its model** for 2 hours until that fails or is out; recognised by a hash of its first message, in memory. One new conversation in ten tries an unmeasured model whose score is within 0.15 of the best.

### Commands
- `api_ranking() -> { mode: "best"|"fastest"|"order", rows: [{ entryId, entryName, model, quality: number|null, reliability: number|null, speed: number|null, quotaLeft: number|null, score, state, detail, retryAt, next }], qualityAt: number|null }`: shares are 0 to 1, null when not known or not measured; rows that can answer first, best score first, then the others. In `order` mode `rows` is empty and the Auto list of `api_providers` counts.
- `set_api_routing({ mode })`. Phone: ranking yes, mode desktop only.

## Changes
Branch `feat/T-193-routers`. `routing/score.rs` (new) and its wiring; `src/providers/`, `ModelControl.tsx`, labels.

## Verification
