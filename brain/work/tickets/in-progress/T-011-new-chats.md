# T-011: Start new Claude Code and Antigravity chats from the hub

- **Type:** feature
- **Status:** in progress
- **Opened:** 2026-12-10 · **Closed:** -
- **GitHub Issue:** -

## Summary
Make "New chat" work: the owner picks a model (grouped "Claude Code · plan" and "Antigravity · quota"), a thinking level, a permission mode and a folder, then sends the first message. The hub starts a new chat in that tool, opens it, and lists it in the sidebar; from then on it is an ordinary chat that can be continued in the hub (T-010) or in the tool. Mockup approved by the owner on 2026-12-10 (`t011_new_hub_chat_mockup`).

## Decision
- The tool's own CLI starts the chat, the same way T-010 continues one, minus the resume flag: `claude -p --model <alias> --effort <level> ...` and `agy --model=<id> ...` with the prompt on stdin. The chat is then the tool's own, saved where it saves its chats.
- The new chat's id comes from the stream's first line (`system/init.session_id`, agy `init.conversation_id`), carried in `ProviderEvent::Started`. Until it arrives the UI keeps the reply under a temporary key.
- When a new chat's reply ends, the core rescans the index before sending the final event, so the history reload and the sidebar both find the chat.
- Models: Claude Code uses the CLI's aliases (fable, opus, sonnet, haiku), which always mean the latest model; Antigravity's list comes from `agy models`, cached after the first read, with thinking levels taken from the model-name suffix (Low, Medium, High, XHigh).
- The folder comes from the UI (the owner picks it), so the core checks it is an existing absolute folder; model ids are checked against the catalog so they can't be read as flags.
- Not in this ticket: the orchestrator starting build jobs from chat (item 4), Ollama, Strata and API models.

## Changes
Branch `feat/T-011-new-chats`.

## Verification
TBD.
