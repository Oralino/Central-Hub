# T-193: Connect any API router (OmniRoute, 9Router, OpenRouter and others)

- **Type:** feature
- **Status:** in progress
- **Opened:** 2026-12-27, **Closed:** -
- **GitHub Issue:** -

## Summary
FreeLLMAPI is the only router Central can use, at one fixed address. Let the owner add any router that has an address and an API key, and use its models in chats, rosters, build jobs and subagents.

## Decision
One general connection with presets, not one adapter per product: they all serve `/v1/models` and `/v1/chat/completions`, and nearly all serve `/v1/messages` (Claude Code) and `/v1/responses` (Codex). Central stores the router's address and its own key only. It never installs routers and never handles the provider accounts inside them. No risk warnings in the UI (owner, 2026-12-27: the products already give them); the existing FreeLLMAPI warning line goes.

### Presets
| id | Name | Default address | Claude Code address |
|---|---|---|---|
| `freellm` | FreeLLMAPI | `http://127.0.0.1:31415` (also found on 3001) | same |
| `omniroute` | OmniRoute | `http://127.0.0.1:20128` | same |
| `9router` | 9Router | `http://127.0.0.1:20128` | same |
| `openrouter` | OpenRouter | `https://openrouter.ai/api` | same |
| `litellm` | LiteLLM | `http://127.0.0.1:4000` | same |
| `bifrost` | Bifrost | `http://127.0.0.1:8080` | address + `/anthropic` |
| `custom` | Custom | empty | same unless given |

### Data
- `<app data>/routers.json`: a list of `{ id, preset, name, baseUrl, anthropicUrl?, claudeCode, codex }`. No secrets. Addresses are stored without a trailing `/` or `/v1`.
- Ids: `freellm` for the migrated or first FreeLLMAPI, else `router-<slug>` (`[a-z0-9-]`, unique, never reused for another router while one has it). The id is the chat source id, the provider id in statuses, jobs and catalog keys (`local:<id>:<model>`), and the key's name (`CentralHub:<id>`).
- Migration: when `routers.json` doesn't exist and this isn't a fresh install (a `freellm` key is saved, or `settings.json` or `rosters.json` exists), it starts with FreeLLMAPI at its default address. Saved chats, rosters and the key keep working because the id stays `freellm`.
- Rosters: `ProviderKind::FreeLlmApi` stays and means router `freellm`. New `ProviderKind::Router` (`"router"`) plus `AgentSpec.router: Option<String>` holding the id; required for that kind, refused for others. Jobs carry the router id as the provider string.

### Commands (camelCase JSON)
- `list_routers() -> { presets: [{ id, name, baseUrl, anthropicUrl, local }], routers: [RouterView] }`
- `RouterView = { id, preset, name, baseUrl, anthropicUrl: string|null, maskedKey: string|null, claudeCode: boolean, codex: boolean }`
- `save_router({ router: { id: string|null, preset, name, baseUrl, anthropicUrl: string|null, claudeCode, codex }, key: string|null }) -> RouterView`. `key: null` keeps the saved key, unless the scheme, host or port of either address changed: then the old key is deleted, so it can't go to another server.
- `remove_router({ id }) -> void` (also deletes its key), `remove_router_key({ id }) -> RouterView`
- `test_router({ router, key }) -> { models: number, modelsError: string|null, chatOk: boolean, chatError: string|null, testedModel: string|null, claudeCode: boolean, codex: boolean }`. Uses the typed key, else the saved one under the same address rule. Saves nothing.
- `detect_routers() -> [{ preset: string|null, baseUrl, needsKey: boolean }]`: only this PC, never sends a key, leaves out routers already added.
- `ProviderStatus` and `LocalSource` get `router: string|null` (the preset id), for the logo.
- Phone: `list_routers` is yes; the rest are desktop only (they change settings and keys, or make the PC call an address).

### Rules
- Keys: Credential Manager and the child's environment or request header only; never in args, logs, errors, `routers.json` or command replies (masked last 4 only).
- Addresses: `https://`, or `http://` to this PC only (the rule `parse_url` already has); no user info, query or fragment.
- A Claude Code child on a router always gets `ANTHROPIC_AUTH_TOKEN`, a placeholder when no key is saved, so it can never fall back to the owner's Claude sign-in and send that to the router.
- The test sends one tiny chat (OmniRoute's model list says nothing about whether chats work), to `auto` if listed, else a `:free` model, else the first. `/v1/messages` and `/v1/responses` are checked with an empty body, which costs nothing: 404, 405 or 501 means not supported.
- Model lists: FreeLLMAPI is asked for `?available=true`. Rows whose `type` isn't chat, or whose id `valid_model` refuses, are left out. Local routers are probed live with the 500 ms limit, hosted ones cached like `api_models` (10 min, failures 1 min); routers are probed at the same time, not one after the other.
- Codex: a router chat can run on Codex when `codex` is true, through `model_providers` config overrides on the command line with the key in an environment variable; the owner's `~/.codex/config.toml` is never written. Chats only; build jobs use Claude Code or Central's tool loop.
- Usage counts as quota, like FreeLLMAPI: Central doesn't know what a router charges.

## Changes
Branch `feat/T-193-routers`.

## Verification
