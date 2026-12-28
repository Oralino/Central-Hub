# T-193: Central's own API router: many providers, your keys, on/off switches

- **Type:** feature
- **Status:** in progress
- **Opened:** 2026-12-27, **Closed:** -
- **GitHub Issue:** -

## Summary
The owner adds keys for API providers (Groq, Google AI Studio, OpenRouter and many more) in Central, switches providers, keys and models on and off, and uses the models in chats, rosters, build jobs and subagents. An Auto model moves on to the next one when a provider is out of quota. No second app needed.

## Decision
- **Central routes itself** (owner, 2026-12-27). Size goal: match FreeLLMAPI's list of chat providers.
- **Out of scope for now** (owner, 2026-12-27): connecting OmniRoute, FreeLLMAPI or a custom address as a row. Keep the design open for it: an entry only needs an address. The existing FreeLLMAPI connection is switched off (owner, same day): not offered in the model menu, Settings, rosters or jobs, and never probed. Its code, the saved key and old chats stay; replying in such a chat asks for another model. One constant turns it back on.
- **Own implementation.**
- **No risk warnings in the UI** (owner).
- **One local relay for everything.** Plain chats, the tool loop, Claude Code and Codex all talk to one server inside Central on `127.0.0.1` (random port, a token per run, like `ollama_relay`). It holds the routing and the translation, and it alone reads provider keys, so no key ever reaches a child process.
- **Models are asked for live** from each provider's `/models`, not hard-coded, so the catalog only holds names, addresses and links and goes stale slowly.
- Rejected: passing keys to Claude Code directly (most providers don't speak its format).

### Screen (approved by the owner 2026-12-27)
Its own page, a sidebar row between Extensions and Usage, laid out like Extensions. [Provider added](../../../design/mockups/api-providers-added.png), [not added](../../../design/mockups/api-providers-new.png), [Auto order](../../../design/mockups/api-providers-auto.png), [model menu](../../../design/mockups/api-providers-menu.png). Leave out what the mockups show of FreeLLMAPI and the Custom address button.

### Modules (`src-tauri/src/routing/`)
| File | Owns |
|---|---|
| `catalog.json`, `catalog.rs` | built-in providers, compiled in |
| `store.rs` | `<app data>/api-providers.json`: what the owner added |
| `health.rs` | key state, cooldowns, model lists and their cache |
| `route.rs` | picks provider and key for a request, fallback |
| `compress.rs` | shortens command output before it is sent; pure |
| `signatures.rs` | what a provider attached to a tool call and wants back (Google's thought signatures) |
| `relay.rs` | the local HTTP server |
| `translate/messages.rs`, `translate/responses.rs` | Anthropic Messages and OpenAI Responses to and from Chat Completions; pure, no I/O |
| `commands.rs` | the Tauri commands |

### Catalog entry
`{ "id": "groq", "name": "Groq", "baseUrl": "https://api.groq.com/openai/v1", "keyUrl": "https://console.groq.com/keys", "docsUrl": "...", "keyless": false, "freeTier": true, "modelsPath": "/models", "fields": [] }`. `baseUrl` is the prefix that `/chat/completions` is added to, always `https://`. `fields` names extra values the address needs, such as Cloudflare's `account_id`, used as `{account_id}` in `baseUrl` (values: letters, digits, `-`, `_`). OpenAI-compatible chat providers only.

### Data
- File: `{ entries: [{ id, enabled, fields, keys: [{ id, label, enabled }], models: { "<model>": true|false } }], auto: [{ entryId, model, enabled }] }`. `id` is the catalog id. `keys` and `auto` are in the order they are tried. No secrets in the file.
- Keys: Credential Manager, `CentralHub:api:<entry>:<key>`.
- `models` holds only what the owner switched. Otherwise a model is on when the provider lists 40 or fewer, or its listed price is zero; a longer list with no zero prices is on in full (was: its first 20, which left Google's newest models off, as it lists the oldest first).
- Connecting adds one model to the end of `auto`: the first that is on, preferring one listed as tool-capable, then a zero price. Removing a provider removes its keys and its Auto rows.
- Chat source and roster provider: `router` (`ProviderKind::Router`), model `<entry>/<model>` or `auto`.

### Commands (camelCase JSON)
- `api_providers() -> { catalog: [{ id, name, keyUrl, docsUrl, keyless, freeTier, baseUrl, fields }], entries: [EntryView], auto: [{ entryId, model, enabled, state, detail, next }] }`; `next` is true for the one Auto would use now.
- `EntryView = { id, name, enabled, fields, keyless, keys: [{ id, label, masked, enabled, state, detail, checkedAt }], state, detail, modelCount, modelsOn, checkedAt }`. `state` is `working | limited | failed | unchecked | off`; `detail` a short sentence or null; times in ms or null; also `retryAt` (ms or null) on keys, entries and auto rows for `limited`.
- `connect_api_provider({ id, fields, key: string|null }) -> EntryView`: checks first; a refused key saves nothing and returns the reason. A key that is only out of quota is saved as `limited`.
- `set_api_provider_enabled({ id, enabled }) -> EntryView`, `remove_api_provider({ id })`
- `add_api_key({ id, label: string|null, key }) -> EntryView` (checked the same way), `update_api_key({ id, keyId, label, enabled }) -> EntryView`, `remove_api_key({ id, keyId }) -> EntryView`, `order_api_keys({ id, keyIds }) -> EntryView`
- `check_api_provider({ id }) -> EntryView`: reads the model list, then one tiny chat per enabled key.
- `api_provider_models({ id }) -> [{ id, contextWindow: number|null, tools: boolean|null, enabled }]`, `set_api_models({ id, models: string[], enabled }) -> EntryView`
- `set_api_auto({ items: [{ entryId, model, enabled }] })`
- Event `api-providers-changed` after any change, a key's state included.
- Phone: `api_providers` and `api_provider_models` are yes; everything else is desktop only (settings and keys).

### Routing
- `<entry>/<model>`: that provider, over its enabled keys in order. `auto`: the enabled Auto rows in order, each over its keys; a row known to lack tools is skipped when the request has tools.
- 429: that key rests until `Retry-After` or the reset header, else 60 s, doubling to 1 h. 401 or 403: `failed` until edited or checked. 5xx, a refused connection or a timeout: next candidate, 30 s rest. 400, 404, 413 and 422 for a named model go back to the caller; in `auto`, the next row is tried. Nothing is retried once the first byte of an answer was passed on.
- Every candidate used up: 429 with one sentence naming what was tried and when the first is back.

### Prompt compression (owner, 2026-12-27)
The relay runs `compress::compress` on the Chat Completions body, after translation. Levels: Off, Standard (default), Strong.
- Only tool results change; the owner's words, system prompts, the model's text and files that were read stay exact, because an edit needs the exact text. Rejected from OmniRoute: rewriting prompts to drop filler words, turning context into images, and shortening by age on every turn.
- Standard: colour codes, redrawn progress lines, repeated lines, runs of passing tests, and a repeat of an earlier output (becomes a pointer to it). Every cut leaves a note for the model.
- Strong adds: the middle of command output over 220 lines, except lines that report problems; and, once the chat fills 3/4 of the model's window, the oldest results.
- The same output always shrinks the same way, so providers' prompt caches keep working; only the 3/4 step changes old messages, in one big step.
- `api_compression() -> { level, savedChars, sentChars }`, `set_api_compression({ level })`; level and running totals are kept in `api-providers.json`. Phone: reading yes, setting desktop only. The control is the page's [Compression tab](../../../design/mockups/api-providers-compression.png).

### Quota tracking (owner, 2026-12-27)
The page's [Quota tab](../../../design/mockups/api-providers-quota.png) shows what was used and what is left; Auto skips a model that has reached a limit.
- **Limits are learned, never guessed** (owner: Auto must know by itself): from the rate-limit headers of normal answers, from the text or details of a refusal (Google, Groq and OpenAI name the limit there), and from OpenRouter's `GET /key`. A learned daily limit is saved, so Auto moves on before the provider refuses. It is forgotten after 7 days without being seen again, by Check now, or when an answer proves it wrong. An own limit is optional. No built-in list of limits: OmniRoute's own docs show how such numbers go stale.
- Usage is counted per key, model and hour in `<app data>/api-usage.json` for 31 days: requests and tokens (from the answer's `usage`, else about 4 characters a token). A provider's day starts at midnight UTC, Google's at midnight Pacific time.
- A 429, 402 or 5xx rests only that model on that key, not the whole key; a refused key is still the whole key. Google's daily quota rests it until its midnight, although Google says "retry in 34 s".
- Counted limits only make Auto skip. A model the owner picked by name is still asked.
- `api_quota({ sinceMs }) -> { entries: [{ id, name, requests, tokens, requestLimit: Limit|null, tokenLimit: Limit|null, perModel: boolean, resetsAt, keys: [{ id, label, masked: string|null, requestLimit, tokenLimit, models: [{ model, requests, tokens, requestLimit, tokenLimit, resetsAt, blockedUntil }] }], ownLimits: [OwnLimit] }] }`; `Limit = { used, limit, period: "day"|"month", source: "provider"|"owner" }`; times ms or null. `requests` and `tokens` count since `sinceMs`; `Limit.used` counts the provider's own day. `perModel`: limits exist only per model, so the provider row has none. A `limit` of 0 means the plan doesn't include the model.
- `set_api_limits({ id, limits: [OwnLimit] })`, `OwnLimit = { model: string|null, requests: number|null, tokens: number|null }`: per key and provider day; `model: null` is the whole key.
- Phone: `api_quota` yes, `set_api_limits` desktop only.

### Rules
- Keys only in Credential Manager, Central's memory and the header to that provider's own address; never in args, child environments, logs, errors, files or replies (masked last 4 only). Provider error text is cut and stripped of the key before it is shown. Redirects are never followed.
- The relay listens on `127.0.0.1` only, refuses a missing or wrong token, a foreign `Host` and any `Origin`, limits request size, and stops the upstream call when its client leaves (runaway cost).
- Children get the relay address and their own token, revoked when the run ends. A Claude Code child therefore always has a token and never falls back to the owner's Claude sign-in.
- Codex: `model_providers` overrides on the command line, `wire_api = "responses"`, token in an environment variable; `~/.codex/config.toml` is never written. Chats only; jobs use Claude Code or the tool loop.
- Usage counts as quota: Central doesn't know what a provider charges.

## Changes
Branch `feat/T-193-routers`. New: `src-tauri/src/routing/`, `src/providers/`, `src/ui/SelectRow.tsx`, `scripts/check-api-catalog.mjs`, provider logos (Lobe Icons, MIT). Changed: chats, jobs, rosters, subagents, usage and the phone policy for source `router`; `codex_app_server.rs` for Codex on the router; Settings, model menu, job templates without FreeLLMAPI.

Differs from the plan: a 401 or 403 about one model (paid, blocked) or from a provider without a key only skips that model, instead of marking the key refused. 402 counts as out of quota. A plain chat whose model gives no text says so. Left out of the catalog: five resellers that couldn't be vouched for (xKiro, CheapLLM, PowerTokens, TokenReply, FreeModel), and Anthropic, which has its own connection.

## Verification
- **Dev app (debug port), real provider (Kilo, keyless):** connect, 446 to 456 models listed live, free ones on; a wrong Groq key is refused with the reason and nothing is saved; plain, Claude Code and Codex chats on `auto`, the last two reading a file with their tools; Auto skipping a refused model and the next one answering; command output of 300 passing tests shortened by 7,909 characters with the failing test still named; model menu with 446 models on, search, Codex tools; Compression and Auto order tabs; Settings without FreeLLMAPI; removal through the dialog; light theme of the page. Test chats archived, test data removed.
- **Found and fixed there:** a paid model's 401 switched off the whole provider; an answer without text showed nothing.
- **Checks:** cargo fmt, clippy, cargo test, typecheck, lint, format, build, npm test.
- **Review:** one reviewer (Gemini): no bugs, two "Consider" (long model lists in the menu, the Add model search reset by a refresh), both fixed.
- **Quota tracking, dev app with real Google and Groq keys:** Groq's daily limit read from its first answer (3 of 100, one of them sent outside Central); one overloaded Google model rested while another on the same key answered; Auto moved to Groq, then showed its minute limit; the Quota tab (Today, 30 days, opened row); the limit dialog (0 refused, 2 saved, Auto skipped the model at it), removed again. A burst of 25 tiny messages gave a real Google 429, read as a per-minute limit with a 6 s rest.
- **Review of the Gemini tool fix and quota tracking:** no bugs, one "Should fix" (two saves of the usage file could overlap) and one "Consider" (adding up huge limits), both fixed.
- **Not tested:** a real daily limit running out (only the real per-minute one; the daily case with Google's format in unit tests), OpenRouter's `GET /key`, several keys on one provider in the app, a build job or roster member on the router, switching an existing chat between router and plan models, dragging to reorder, the phone, the packaged app.
