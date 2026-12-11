# T-033: Local · API models in the new-chat picker

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-11 · **Closed:** 2026-12-11
- **GitHub Issue:** -

## Summary
The owner can't pick a local model for a new chat: the "Local · API" group in the model picker is a placeholder ("Ollama, Strata and API keys come later.", `src/components/NewChatControls.tsx:179`), left there by T-011. This ticket fills that group with real models and adds the Engine picker. It's the first of three: T-034 (Claude Code tools engine) and T-035 (plain chat engine) make the picks run. During the work the owner also asked for the picker's groups to fold, since the menu had grown long.

Mockups approved by the owner on 2026-12-11: `local_api_chat_mockup` (Local · API sources, the Engine picker, Plain chat hides the permission picker) and `collapsible_model_groups_mockup` (group headings fold).

## Decision
- **Sources, in this order:** Ollama, Strata, FreeLLMAPI, Anthropic API, OpenAI API. `local_sources` (`src-tauri/src/chats/runs.rs`) builds them from the existing `provider_statuses_with`. That function already probes the three local servers with 500 ms timeouts and reports whether keys are saved, so one source of truth serves Settings, the Roster and the picker. Strata's status now lists the model `strata connect` reports.
- **Paid APIs:** fixed model ids (the ones the Roster suggests), shown only when a key is saved in Credential Manager. Opening the menu never makes a paid call and never reads a key, only whether one exists.
- **Empty sources** say why in their name line ("Strata: Strata isn't running.", "OpenAI API: No key saved. Add one in Settings > Providers."). This replaced the mockup's clickable "No key saved" row: the composer has no route to Settings, and a note doesn't pretend to be an action.
- **Staleness:** if a local server listed nothing, the catalog isn't cached and the next menu open asks again, so starting Ollama later works without a restart.
- **Engines per source:** Claude Code tools needs an Anthropic-style endpoint (Ollama, Strata, FreeLLMAPI, Anthropic API). OpenAI API is Plain chat only, and its Claude Code option is disabled with the reason. The pick remembers the engine. If a source can't run the remembered one, its first engine is used.
- **Until T-034/T-035:** Send on a local pick says "Chats on <source> models aren't ready yet. They come in the next update." It doesn't fail at the core.
- **Folding:** `MenuGroup` (shared, `src/ui/Menu.tsx`) gains `collapsed`, `onToggle` and `summary`. The heading becomes a `menuitem` with `aria-expanded`, so it's in the arrow-key order, and it folds without closing the menu. A folded heading shows the current pick if it's inside, else "N models". `Menu` gets `relayout()`, because it only measured its position on open: without it, unfolding a group in an upward menu ran off the screen. Its first-item focus moved to once per opening, so a relayout doesn't steal focus. Folds are remembered in localStorage (`hub.modelGroups`).
- **Rejected:** a free-text "custom URL" source. The owner picked the named sources first; a generic OpenAI-compatible URL can be its own ticket. Also rejected: folding each source inside Local · API, which the mockup didn't ask for.

## Changes
Branch `feat/T-033-local-api-picker`.
- Core: `src-tauri/src/chats/runs.rs` (`Engine`, `LocalSource`, `ModelCatalog.local`, `local_sources` and its test), `src-tauri/src/providers/mod.rs` (Strata models).
- UI: `src/components/NewChatControls.tsx` (Local · API group, Engine picker, picks `source` and `engine`, `useFoldedGroups`), `src/components/ChatView.tsx` (Send note, no permission picker for Plain chat), `src/ui/Menu.tsx` (collapsible `MenuGroup`, `relayout`), `src/chats/api.ts`, `src/chats/devMock.ts`.
- Docs: `brain/design/DESIGN.md` (New chat), `brain/design/COMPONENTS.md` (MenuGroup props), `brain/engineering/ARCHITECTURE.md`.
- PR [#19](https://github.com/Oralino/Central-Hub/pull/19), merged 2026-12-11 as `d8921c8`. Commits:
  - `2b037cc` feat: list local and API models and fold groups in the new-chat picker (T-033)
  - `9b27c48` docs: add screenshots for T-033 to T-037 (T-033)

## Verification
- `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` (224 passed, including `local_sources_list_running_servers_and_keyed_apis_only`); `npm run typecheck`, `npm run lint` and Prettier are clean.
- Dev UI (mock data): the Local · API sources render as in the mockup. Picking `qwen38-27b-64k` shows "Engine: Claude Code tools". Plain chat removes the permission picker. Send shows the not-ready note. Folding two groups keeps the menu open, with its bottom edge still at the composer (703 px before and after); the headings read "4 models" and stay folded after closing and reopening.
- Free gateway review (gemini-3.6-flash): 1 finding, dropped. It read `newChat.source` as the pick's id, but it's the resolved source, and the browser test showed the gate working.
- `code-reviewer`: no key leak, no paid call, no focus regression in other menus. Fixed:
  - (1) A catalog that reloads after the menu has opened could misplace the menu. `Menu` now re-places itself whenever its height changes (ResizeObserver). A list with a local server down is kept for 15 s instead of being probed on every open.
  - (2) The Engine picker showed for a remembered model that's no longer listed. Now it shows only once the model is in the catalog.
  - (3) A folded group hid "Claude Code isn't installed." Its summary now reads "Not installed" or "Unavailable".
  - (4) Picking a local model reset the remembered thinking level. It's now kept.
  - (6) FreeLLMAPI refusing the hub read as "isn't running". A 401 or 403 now reads "running but refused the hub. Add its access token", in the picker and in Settings. This was also seen in the real app: no token is saved on this PC.
- Moved: (5) a hidden permission mode must not apply to Plain chat; it's now a rule in T-035.
- Real app (`tauri dev` window, over the debug port): `list_models` lists the 5 Ollama models on this PC. Strata reads "not installed". FreeLLMAPI reads the token note. Anthropic and OpenAI read "No key saved".
