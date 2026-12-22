# T-131: Model lists update by themselves

- **Type:** bug
- **Status:** in progress
- **Opened:** 2026-12-21 · **Closed:** -
- **GitHub Issue:** -

## Summary
Opus 5.6 and Sonnet 5.6 were missing from the model picker, which still said "Opus 5.5" and "Sonnet 5.5". New models should show up without a Central release (owner, 2026-12-21).

## Cause
The Claude Code and API model lists, and the names of the models, were constants in `chats/runs.rs`. The `opus` alias already ran Opus 5.6; only its label was old. Antigravity's list was read live but kept until the app closed.

## Decision
Every list comes from the tool or API that owns it:
- **Claude Code:** the `models` in its reply to a stream-json `initialize` request. No prompt is sent, so it is free, and it takes about 0.7 s. Run without the owner's settings, hooks and MCP servers. Models the CLI marks `overflow` (its own menu folds them away) are left out. `opusplan` isn't in the reply, so it is added.
- **Anthropic and OpenAI API:** `GET /v1/models` with the saved key (free). OpenAI's is cut to the 12 newest chat models, plus the built-in ones it still has.
- **Antigravity, Codex:** their CLIs' lists, as before; Antigravity's is now read again too.
- Lists are kept 10 minutes and a failure 1 minute; a failed read keeps the last good list. Without any list, Claude's aliases are offered with no version in the name, so a name can't be wrong.
- Names of unlisted Claude models come from the id (`claude-opus-5-6` is "Opus 5.6").
- With both `opus` and `claude-opus-5-5` listed, the picker matches the exact id first (`src/chats/modelMatch.ts`).
- Rosters offer the same live lists; the job presets use the `opus` and `sonnet` aliases.

Rejected: only adding 5.6 to the constants (stale again at the next release); Claude's `default` entry (repeats another row).

Known limits: prices (`usage/pricing.rs`) are still typed in, as no API lists them; an unknown model is priced by its nearest listed prefix or the highest rate. Antigravity's `opus` alias for old rosters stays on 5.5, the newest it offers.

## Changes
- New: `src-tauri/src/chats/claude_models.rs`, `src-tauri/src/providers/api_models.rs`, `src/chats/modelMatch.ts`, `tests/chats/modelMatch.test.ts`.
- `chats/runs.rs`, `chats/mod.rs`, `chats/handoff.rs`, `providers/process.rs` (`collect`), `usage/pricing.rs` (5.6 rows), `lib.rs` (read at launch); `NewChatControls.tsx`, `ModelControl.tsx`, `modelControlProps.ts`, `ChatView.tsx`, `RosterView.tsx`, `AgentModal.tsx`, `StartJobDialog.tsx`.
- PR #128, branch `feat/T-132-tool-auto-update`. Commit: 20baf99 fix: read model lists from each CLI and API so new models show up.
- PR #127 (T-130) uses the removed `CLAUDE_MODELS` in `subagents/catalog.rs` and `agy_models` with two arguments: whichever merges second needs that adapted.

## Verification
- **Dev app (debug port):** `list_models` returned Opus 5.6, Opus 5.5, Sonnet 5.6, Sonnet 5.5, Fable 5.2, Haiku 5.5 and Opus Plan, plus 16 Anthropic API models. Picking Opus 5.6, Opus 5.5 and Sonnet 5.6 each checked only its own row. A remembered `claude-opus-4-8` became Opus 5.6. `start_chat` refused a flag-like id and unknown Claude Code and API models. 25 existing chats opened with a model name; one that ran 5.6 changed from "Opus 5.5" to "Opus 5.6". The roster dialog listed the live models.
- **QA:** lint, format, build, 112 frontend tests, `cargo fmt`, clippy, 958 Rust tests, secret and leftover searches: all passed.
- **Review:** six findings, all fixed (keep the last good API list, fall back when a remembered model is gone, fetch only the API being used, keep built-in OpenAI models, notice a replaced key, retry a fallback list sooner). The fixes were not reviewed a second time.
- **Not tested:** sending a message on a new model, the live OpenAI list (no key saved; unit tests only), offline behaviour, light theme, narrow window.
