# T-112: Antigravity chats show "Antigravity" instead of their model's name

- **Type:** bug
- **Status:** done
- **Opened:** 2026-12-14 · **Closed:** 2026-12-15
- **GitHub Issue:** -

## Summary
An Antigravity chat that never switched models showed "Antigravity" in the model picker and no model in its header, instead of the model it runs on. Owner: showing the model name is mandatory. Found while testing [T-110](T-110-send-while-working.md) PR 2; the same on `main`.

## Cause
`ChatsState::transcript` set `model` / `model_label` for Hub, Claude Code and Codex chats from their history, but for Antigravity only from a model-switch thread segment. Every other Antigravity chat had none, so the window fell back to the tool name.

## Decision
`load_transcript` reads the model an Antigravity conversation last ran on from its `.db` (`antigravity_acp::last_model`, added in T-110) and names it as the picker does: `runs::agy_model_named` splits the full id (`gemini-4-neon-low`) into the family, the level and the `agy models` label ("Gemini 4 Neon (Low)"). A model no longer in the list is named from its id ("claude-sonnet-4-6" is "Claude Sonnet 4.6"). A conversation that never ran a model (no metadata) keeps "Antigravity". The model picker drops a level already in the label before adding its own " · Medium", so it reads "Gemini 4 Neon · Medium" (this also fixes the doubled level after a model switch, whose segment labels carry the level).

## Changes
- Merged in PR #104 (2026-12-15).
`src-tauri/src/chats/mod.rs` (`load_transcript`), `src-tauri/src/chats/runs.rs` (`agy_model_named`, test), `src/components/ModelControl.tsx` (level not doubled). Branch `feat/T-110-send-while-working`.

## Verification
Unit test `an_antigravity_model_is_named_as_in_the_picker` (list and fallback names, levels, versions). Dev app: `load_transcript` on all 28 Antigravity chats: 26 named (for example "Gemini 4 Hydrogen (Low)", "Claude Sonnet 5.5 (Medium)", "Gemini 3.8 Flash (Medium)", "Claude Sonnet 4.6"); the 2 without a name are test conversations that never ran a model. An existing chat opened in the window: picker "Gemini 4 Neon · Medium", callout "Keep going on Gemini 4 Neon (Medium)". `code-reviewer`: no bugs; fixed: opening a chat no longer runs `agy models` (it names the model from the cached list, else from the id, so a failing or slow `agy` can't hold a chat's load), the level in the model's own id wins over a thread's stored one, "XHigh" written as agy writes it and matched by the picker against "Extra high", a level-less id from a family with levels named from the list, and only one- or two-digit parts join as a version (a date stays apart). Not tested: light theme.
