# T-193: Central's own API router: many providers, your keys, on/off switches

- **Type:** feature
- **Status:** in progress
- **Opened:** 2026-12-27, **Closed:** -
- **GitHub Issue:** -

## Summary
The owner adds keys for API providers (Groq, Google AI Studio, OpenRouter and many more) in Central, switches providers and keys on and off, and uses their models in chats, rosters, build jobs and subagents. An Auto model moves on to the next provider when one is out of quota. No second app needed; FreeLLMAPI, OmniRoute or any other address can be a row too.

## Decision
- **Central routes itself** (owner, 2026-12-27), instead of only connecting to FreeLLMAPI or OmniRoute. Size goal: match FreeLLMAPI's list of chat providers.
- **Own implementation.** Those projects (MIT) show what is possible; their code is not copied or translated line by line, and their catalog files are not imported. Write from the public API docs of OpenAI, Anthropic and each provider. If a part ever is ported closely, its MIT notice must be added.
- **No risk warnings in the UI** (owner): the existing FreeLLMAPI warning line goes.
- **One local relay for everything.** Plain chats, the tool loop, Claude Code and Codex all talk to one server inside Central on `127.0.0.1` (random port, a token per run, like `ollama_relay`). It holds the routing and the translation, and it alone reads provider keys, so no key ever reaches a child process.
- **Models are asked for live** from each provider's `/models`, not hard-coded, so the catalog only holds names, addresses and links and goes stale slowly.
- Rejected: one adapter per product (same work many times); passing keys to Claude Code directly (most providers don't speak its format).

### Screen (mockup, waiting for the owner's OK)
Its own page, a sidebar row between Extensions and Usage, laid out like Extensions (the Settings window is too small for list, details and menu). [Provider added](../../../design/mockups/api-providers-added.png), [not added](../../../design/mockups/api-providers-new.png), [Auto order](../../../design/mockups/api-providers-auto.png), [model menu](../../../design/mockups/api-providers-menu.png); source `api-providers.js` beside them. It adds to the design below: a switch per model, keys that can be reordered, and Auto as an ordered list of models (provider plus model, each with a switch) instead of the provider order.

### Modules (`src-tauri/src/routing/`)
| File | Owns |
|---|---|
| `catalog.json`, `catalog.rs` | built-in providers, compiled in |
| `store.rs` | `<app data>/api-providers.json`: what the owner added; migration |
| `health.rs` | key state, cooldowns, model lists and their cache |
| `route.rs` | picks provider and key for a request, fallback |
| `relay.rs` | the local HTTP server |
| `translate/messages.rs`, `translate/responses.rs` | Anthropic Messages and OpenAI Responses to and from Chat Completions; pure, no I/O |
| `commands.rs` | the Tauri commands |

### Catalog entry
`{ "id": "groq", "name": "Groq", "baseUrl": "https://api.groq.com/openai/v1", "keyUrl": "https://console.groq.com/keys", "docsUrl": "...", "keyless": false, "freeTier": true, "modelsPath": "/models", "fields": [] }`. `baseUrl` is the prefix that `/chat/completions` is added to. `fields` names extra values an address needs, such as Cloudflare's `account_id`, used as `{account_id}` in `baseUrl`. OpenAI-compatible chat providers only. Local rows `freellm` (`http://127.0.0.1:31415/v1`), `omniroute` and `9router` (`http://127.0.0.1:20128/v1`), `litellm` (`:4000/v1`), `bifrost` (`:8080/v1`) carry `"router": true`.

### Data
- `ProviderEntry = { id, catalogId: string|null, name, baseUrl, fields, enabled, keys: [{ id, label, enabled }] }`; the list order is Auto's order. Ids: the catalog id, or `custom-<slug>`. No secrets in the file.
- Keys: Credential Manager, `CentralHub:api:<entry>:<key>`. The key already saved as `CentralHub:freellm` is read as entry `freellm`, key `main`, and stays where it is.
- Migration: no file yet, and a `freellm` key, `settings.json` or `rosters.json` exists: start with a `freellm` entry, enabled.
- Chat source and roster provider: `router` (`ProviderKind::Router`), model `<entry>/<model>` or `auto`. The old source `freellm` and `ProviderKind::FreeLlmApi` keep working and mean `freellm/<model>`; they aren't offered for new picks.

### Commands (camelCase JSON)
- `api_providers() -> { catalog: [{ id, name, keyUrl, docsUrl, keyless, freeTier, router, baseUrl, fields }], entries: [EntryView] }`
- `EntryView = { id, catalogId, name, baseUrl, fields, enabled, keyless, keys: [{ id, label, masked, enabled, state, detail, checkedAt }], state, modelCount }`; `state` is `working | limited | failed | unchecked | off`; `detail` a sentence or null; `checkedAt` ms or null; `limited` detail says until when.
- `add_api_provider({ catalogId: string|null, name: string|null, baseUrl: string|null, fields, key: string|null }) -> EntryView`
- `update_api_provider({ id, name, baseUrl, fields, enabled }) -> EntryView`, `remove_api_provider({ id })`, `order_api_providers({ ids })`
- `add_api_key({ id, label, key }) -> EntryView`, `update_api_key({ id, keyId, label, enabled, key: string|null }) -> EntryView`, `remove_api_key({ id, keyId }) -> EntryView`
- `check_api_provider({ id }) -> EntryView`: reads the model list, then sends one tiny chat per enabled key.
- `api_provider_models({ id }) -> [{ id, name, contextWindow: number|null }]`
- `detect_routers() -> [{ catalogId: string|null, baseUrl }]`: this PC only, never sends a key, skips those already added.
- Event `api-providers-changed` after any change of an entry or a key's state.
- Phone: `api_providers` and `api_provider_models` are yes; everything else is desktop only (settings and keys).

### Routing
- `<entry>/<model>`: that provider, over its enabled keys. `auto`: enabled providers in order; for each, its first usable chat model (tool-capable when the request has tools and the list says so).
- 429: that key rests until `Retry-After` or the reset header, else 60 s, doubling to 1 h. 401 or 403: `failed` until edited or checked. 5xx, a refused connection or a timeout: next candidate, 30 s rest. 400, 404, 413 and 422 for a named model go back to the caller; in `auto`, the next candidate is tried. Nothing is retried once the first byte of an answer was passed on.
- Every candidate used up: 429 with one sentence naming what was tried and when the first is back.

### Rules
- Keys only in Credential Manager, Central's memory and the header to that provider's own address; never in args, child environments, logs, errors, files or replies (masked last 4 only). Provider error text is cut and stripped of the key before it is shown.
- Addresses: `https://`, or `http://` to this PC only; no user info, query or fragment. Redirects are never followed. A changed scheme, host or port deletes the entry's keys unless a new key comes with it.
- The relay listens on `127.0.0.1` only, refuses a missing or wrong token, a foreign `Host` and any `Origin`, limits request size, and stops the upstream call when its client leaves (runaway cost).
- Children get the relay address and their own token, revoked when the run ends. A Claude Code child therefore always has a token and never falls back to the owner's Claude sign-in.
- Codex: `model_providers` overrides on the command line, `wire_api = "responses"`, token in an environment variable; `~/.codex/config.toml` is never written. Chats only; jobs use Claude Code or the tool loop.
- Usage counts as quota: Central doesn't know what a provider charges.

## Changes
Branch `feat/T-193-routers`.

## Verification
