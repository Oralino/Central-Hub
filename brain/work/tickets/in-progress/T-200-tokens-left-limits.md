# T-200: Tokens left: Cloudflare, Cohere, the full month and requests limits

- **Type:** change
- **Status:** in progress
- **Opened:** 2026-12-28 · **Closed:** -
- **GitHub Issue:** -

## Summary
Four changes to the tokens left on the Quota tab (T-195), asked for by the owner:
1. Count Cloudflare and Cohere.
2. Show what a full month gives, next to what is left now.
3. A provider that limits requests and tokens gives only what the first one to end allows.
4. Correct the "Free tier" flags.

## Decision
- Numbers come from the providers' own pages (`quota/published.json`). [OmniRoute's free tier list](https://github.com/cheaper-inference/OmniRoute/blob/release/v3.8.57/docs/reference/FREE_TIERS.md) was used only as a pointer; no code or numbers copied.
- Cloudflare: 10,000 neurons a day become tokens by its price per model, with a quarter of a chat counted as written by the model. Always an estimate.
- Cohere: 1,000 calls a month for the whole key. Requesty and Routeway: 200 requests a day for the whole key, from their pricing pages.
- Added to the built-in list on the owner's request: xKiro, DreamPrompting, PlugSky and Zylo (addresses checked against OmniRoute's provider list as a pointer). Limits from their own pages: xKiro 500k tokens a day, PlugSky 100 requests and 50k tokens, Zylo 7,200 requests and 200k tokens; DreamPrompting gives no number.
- "Free tier" now means confirmed: stated on the provider's own page, or a free key that worked in the app. Providers not confirmed or not checked lost the tag (owner request).
- Zylo lists its models under `text`, which Central now reads.
- A model whose name ends in `:free` counts as free. Routeway and Meldport give no zero price, so all their models were switched on and the key check asked paid ones ("needs credit"). With only the `:free` ones on, both passed in the dev app.
- Requests and tokens both limited: the smaller of the two, for today, this month and a full month. Tokens per request are the owner's average once there are 5 requests of 100 tokens or more, else 1,000. So an unused SambaNova or Groq model shows less than its token limit.
- Only shown: what Central API skips is unchanged.
- Flags: SambaNova marked free, Public AI and LLM7 not. NaVy left (its site refuses automated reading) and Morph left unmarked.
- A "Turn all free on/off" button next to "Turn all on/off" ([mockup](../../../design/mockups/central-api-free-toggle.png), approved by the owner). It changes only the free models matching the search, and is hidden where none is free. xKiro's `access_tier` decides what is free there, so its four "premium" `:free` promotions don't count. Tried in the dev app on xKiro: off, on, with a search, a search with only paid models; the owner's switches ended as before.

## Changes
Branch `feat/T-193-routers`, [PR 173](https://github.com/Oralino/Central-Hub/pull/173). `quota/budget.rs`, `quota/published.json`, `routing/catalog.json`, `src/providers/` (`QuotaBudget.tsx`, `display.ts`, `api.ts`, `devMock.ts`), `tests/providers/display.test.ts`. The card also names each provider with models of unknown limit. Mockup: [full month](../../../design/mockups/central-api-quota-full-month.png).

## Verification
- `cargo test` 1,297, clippy with warnings as errors, fmt, `npm test` 247, typecheck, lint, format check: all passed.
- Dev app with the owner's real providers: the Quota tab in Today and This month, and a narrow (820 px) window. Model names were cut off in two columns, so two columns now start on a wider window.
- Reviewer (Gemini Hydrogen): two findings, both fixed and re-checked (an owner's daily limit replaced Cohere's monthly one; the Cloudflare note could go missing).
- Not tested: light theme, keyboard pass, several keys on one provider in the app, the phone, a real limit running out, the packaged app.
- Known: the Cloudflare line counts its paid-plan models among those "you can use, limit not known yet".
