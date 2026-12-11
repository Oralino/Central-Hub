# T-035: Chat engine "Plain chat" with hub-owned history

- **Type:** feature
- **Status:** open
- **Opened:** 2026-12-11 · **Closed:** -
- **GitHub Issue:** -

## Summary
A new chat with a Local · API model and the engine "Plain chat" talks to the model's API directly. It's text only, with no tools, and works with any model, including small ones and OpenAI. No other tool owns these chats, so the hub saves them itself and lists them in a "Hub" group in each project. They can be continued like any other chat. Depends on T-033.

## Decision
- **Storage:** one JSON file per chat in `<app data>/chats/<uuid>.json`, holding the title, folder, source, model, timestamps and messages (role and text). No keys. Writes go to a temp file first and are then renamed, so a crash can't leave half a file. The index reads only the headers, the way the sidebar reads the other tools.
- **New `Tool::Hub`** (label "Hub") in `extensions::model::Tool`, so the index, transcript, sidebar and `send_chat_message` treat these chats like the others. `can_continue` is always true.
- **Multi-turn:** `TaskRequest` gets `history: Vec<Message>` (empty by default, so workers don't change). The Ollama, OpenAI-compatible (FreeLLMAPI, Strata, OpenAI) and Anthropic API providers send history plus the prompt as their messages. Old turns are dropped first once the history goes over a character budget, and the view says when that happened.
- **Saving:** the user turn is saved when sent. The reply is saved on `Done`, and on `Cancelled` or `Failed` with the text that arrived so far, so nothing the owner saw is lost. The title is the first line of the first message, cut to 60 characters.
- **No permission mode:** the composer hides the permission picker for Plain chat (T-033), but its `mode` state keeps the last value. Plain chat must send no mode at all and ignore it in the core, so a mode the owner can't see is never applied (from the T-033 review).
- **Cost:** API sources count tokens in Usage the way workers do (T-015).
- **Rejected:** keeping plain chats only in memory; and SQLite (a new dependency for a few small files).

## Changes
- `src-tauri/src/extensions/model.rs` (`Tool::Hub`), `src-tauri/src/chats/` (a new `hub.rs` store, index merge, transcript, `plan_new`/`plan_run` for Hub), `src-tauri/src/providers/{mod,ollama,openai,freellm,strata,anthropic_api}.rs` (`history`), `src/chats/*`, `src/ui/ProviderMark.tsx` (Hub mark, if needed).
- Docs: `ARCHITECTURE.md`, `WALKTHROUGH.md`, `DESIGN.md` (Hub group).

## Verification
- Planned: store tests (atomic write, a corrupt file skipped with a warning, title); provider tests (history sent in order, budget drop); real chats on Ollama and FreeLLMAPI with 3 turns, then restart the app and continue; `code-reviewer`.
