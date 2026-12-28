# T-201: Central API Auto gets stuck on one unpaid or failing provider

- **Type:** bug
- **Status:** in progress
- **Opened:** 2026-12-28 · **Closed:** -
- **GitHub Issue:** -

## Summary
With Requesty connected on a free account, Central API on Auto (`Best` mode) repeatedly failed with HTTP 429 listing 8 Requesty paid models (`needs credit or a paid plan`) and never tried any of the other 20 working providers.

## Cause
Three bugs compounded each other:
1. **Unrecognised pricing format:** Requesty's `/v1/models` puts prices in top-level `input_price` / `output_price` (and an array `pricing`) and tool support in `supports_tool_calling`. `health::parse_models` only checked object `pricing.{prompt,input}` / `pricing.{completion,output}`, so all 841 Requesty models had `free = false` (even the 4 zero-priced ones). With `any_free == false`, `store::models_on` turned all 841 paid models on by default.
2. **Per-model-only 402 rest:** `Failure::NoCredit` rested only the single model that failed, not the key's other paid models. Every message tried 8 more Requesty paid models.
3. **No provider diversity in `route::plan` or failover deferral in `relay::serve`:** `route::plan` broke at `MAX_TRIES = 8` before `serve` ran, so one provider with 8+ high-scoring models took all 8 candidate slots and locked out every other provider. Even when a provider returned 402, 5xx, or repeated 429s, `serve` kept hammering its remaining models instead of moving to another provider.

## Decision
- **Pricing & tool parsing (`health.rs`):** recognise `input_price`/`output_price` (top-level and array `pricing[0]`), `supports_tool_calling`, `isFree`, `pricing.input_per_million_usd`/`output_per_million_usd` and nested `pricing.input.price_per_million_t`/`output.price_per_million_t`.
- **Probe order (`commands.rs`):** probe free models before paid ones (`(!m.free, m.tools != Some(true))`) so connecting or checking a mixed provider tests its free models first.
- **Paid-tier 402 rest (`health.rs`):** on a provider that lists free models, a 402 on a non-free model rests a `*paid` slot on that `(entry, key)` for `NO_CREDIT_REST` (persisted in `api-health.json`), skipping all other paid models on that key while keeping its free models usable. A later success on a non-free model clears `*paid`.
- **Cross-provider failover (`route.rs`, `relay.rs`):** in scored Auto modes, `route::plan` caps each provider at 2 primary slots (up to 24 plan rows across providers, with overflow appended so single-provider setups keep all 8 tries) and caches key loads per `(entry, key)`. `relay::serve` enforces `MAX_TRIES` on actual attempts, defers other candidates of a provider after `Unavailable` or `Silent` and of a key after `NoCredit` or a second `Limited`, and lists this request's failed attempts before pre-skipped resting models in `used_up`.
- **Follow-up after testing with a real chat (2026-12-28):** the owner's test message ("read my junior new grad resume") still hung on Claude Code. Replayed in a scratch folder: 45 s went to a silent NVIDIA model that had never answered, then Zylo `glm-5.3-flash` streamed "The selected model is temporarily unavailable. Please retry or choose another model." as text and a 502 right after it. The relay had already passed that text on, so no other model could answer, and Claude Code asked again without streaming, where each silent model gets 3 minutes. So:
  - While another model could still answer, the start of a stream is held back until it has 200 characters, a tool call, a proper end, or a piece that comes 3 seconds or more after its first words. An error before that moves on to the next model. The client sees the first words a moment later; when a model pauses right after a few words, they show with its next piece.
  - Only words, thinking or a tool call count as an answer in time. An opening chunk without any does not.
  - A model that never answered here gets 20 s for its first words (45 s once it has) and 90 s for an answer in one piece (3 min once it has).
  - The skip of a key after two 402s is removed: on a provider that doesn't mark its free models it hid ones that work. Its models still come last.
  - Rejected: asking two models at once, which would use up free quotas twice as fast.
- **Phone:** no new commands or screens; existing routing commands and phone policy are unchanged.

## Changes
Branch `fix/T-201-auto-routing-no-credit-and-diversity`. `src-tauri/src/routing/health.rs`, `commands.rs`, `route.rs`, `relay.rs`, `tests.rs`.

## Verification
- **Dev app via CDP (`scripts/cdp/cdp.mjs`, owner's real providers):**
  - `api_provider_models("requesty")`: 808 models total, 4 free (`nvidia/nemotron-3.5-lightning-30b-a3b`, `nvidia/nemotron-3-ultra-550b-a55b`, `nvidia/nemotron-3-nano-omni-30b-a3b-reasoning`, `google/gemma-4-31b-it`), all 4 with `tools: true` and `enabled: true`, 804 paid models off by default.
  - `check_api_provider("requesty")`: returned `state: "working"`, `modelsOn: 4`, no 402/429 rests from paid probes.
  - `api_ranking()`: `Best` mode top entries are healthy free-tier models across OpenRouter, Zylo, NVIDIA, Cloudflare, Google, xKiro, Z.ai (no Requesty paid models).
  - Real Central API (`source: "router", model: "auto"`, plain engine) chat in `~/central-scratch`: OpenRouter `z-ai/glm-5.3:free` returned out of quota, Auto immediately failed over to Zylo `step-5-preview` and answered; test chat (`hub-18f558e937f5b57c20680`) archived afterward. Re-verified Requesty free count (4/808) and ranking on rebuilt binary after review fixes.
- **Checks:** `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` (1,301 passed, 0 failed, 14 ignored), `npm run format:check`, `npm run typecheck`, `npm run lint`, `npm test` (247 passed, 0 failed).
- **Review (Sonnet 5.6, read-only + QA searches):** 4 findings (multi-key 429s consuming 8 tries, deferral applying in `Mode::Order`, partial 402 max-tokens consider, tiered `pricing[]` array check); fixed findings 1, 2, and 4 with tests; follow-up review confirmed clean; QA searches passed (no secrets, tracked `.env`, debug leftovers, or AI attribution).
- **Not tested:** live 402 paid-model exhaustion on a real Requesty paid model manually switched on, multi-key real provider keys in the dev app, light theme, packaged build.
- **Follow-up (2026-12-28), dev build on real providers, Claude Code on Central API Auto, a made-up resume in `~/central-scratch/t202-scratch`:**
  - Before: 72 s without a word, then Zylo's "temporarily unavailable" text and a hang; stopped after almost 5 minutes without an answer.
  - After: first step after 31 s, the whole resume pasted after 3 min 23 s. Auto passed over 4 silent models (105 s in all) and 2 out of quota, and xKiro `qwen/qwen3.7-plus:free` finished. A second try answered in 6 s, as the silent ones rest, but that model asked for the file's path instead of looking for it.
  - The Zylo false start did not come up again live; a test covers it. Tests also cover a pause after the first words, short and empty ends, and models after two 402s. One older timing test failed once right after a compile and passed in every run since.
  - Review through the team (Sonnet 5.6): the wait still ran while text was held back, an end without words counted as a failure, and a failed start was not counted for the quota. All fixed; the follow-up was clean.
  - Not tested: Codex on Auto in the app, the owner's real resume folder.
