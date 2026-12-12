# T-043: Switch models in an open chat, with a context handover

- **Type:** feature
- **Status:** open (owner decisions in and mockup v2 approved, 2026-12-11)
- **Opened:** 2026-12-11 · **Closed:** -
- **GitHub Issue:** -
- **ID note:** T-042 is kept for the friend's PR #22 (usage charts), which needs to move off its clashing T-041.

## Summary
At the moment an open chat is locked to the model it started on: the composer has no model picker once a chat exists. The owner wants to switch models seamlessly. For example, a chat started on Claude whose tokens run out should be able to carry on in Gemini. Switching must not bloat the context the next model receives.

## What others do (research, 2026-12-11)
- **Cursor, LibreChat, TypingMind:** in the same chat, the switch carries the conversation over. LibreChat sends the whole thread to the new provider. Open WebUI also sends the full history by default; an optional Context Compaction feature summarizes older messages and keeps the newest ones.
- **Aider:** `/model` switches mid-chat. Older history is condensed by a cheaper "weak model" once it passes `--max-chat-history-tokens`, and the main model does that job when no weak model is set.
- **Amp's Handoff:** replaced compaction. Amp writes a focused brief and starts a fresh thread from it, and you choose what goes forward. Codex CLI's compaction prompt likewise asks for "a handoff summary for another LLM that will resume the task".
- **Risks people report:**
  - Switching models costs a full prompt-cache miss.
  - A target with a smaller context window silently truncates the history.
  - A model continuing from another model's transcript can drift. A 2026 study measured swings from −8 to +13 points.
  - The study that tested summary handoffs had the old model summarize each session for a successor, and kept the original request verbatim.
  - The common advice is to switch at natural boundaries and to pass an explicit summary rather than the raw transcript.
- Sources:
  - https://forum.cursor.com/t/if-i-change-a-model-will-the-new-model-know-the-previous-context/43939
  - https://docs.openwebui.com/troubleshooting/context-window.md
  - https://librechat.ai/docs/features
  - https://aider.chat/docs/usage/commands.html
  - https://ampcode.com/news/handoff
  - https://arxiv.org/abs/2603.03111
  - https://arxiv.org/pdf/2610.19712
  - https://www.mindstudio.ai/blog/why-not-switch-models-mid-conversation-ai-coding-agents

## How the hub's chats hold history today
- **Claude Code chats:** history lives in Claude Code's own session file, and the hub resumes it with `--resume`. `chat-backends.json` pins a Local · API model to the chat (T-034).
- **Antigravity chats:** history lives in agy's conversation store, and the hub resumes it through the CLI.
- **Hub (Plain) chats:** the hub keeps the whole history itself (`HubChat.messages`) and sends the newest 60k characters with each message (`trim_history`, T-035). Source and model are fields on the chat.

## Decision (owner, 2026-12-11; mockup v2 `../shots/T-043/swap-mockup-v2.png`)
An earlier draft continued same-tool switches with the full history. The owner pointed out that every switch rereads the whole chat anyway: prompt caches belong to one model, so the first message on the new model reads everything at full price, and on a local model it means reprocessing the whole chat. That led to the plan below.

1. **Picker in an open chat:** the new-chat model picker also appears in an open chat's composer. Every model can be picked, Claude Code to Claude Code included. Each model shows its quota left, and the menu shows what each way of carrying the chat over sends ("Handoff · 2.8k tokens", "Full history · 84k tokens").
2. **An always-ready handoff:**
   - After each reply, once the chat has grown enough, the hub updates the chat's handoff in the background, from the previous handoff plus the new messages.
   - It holds the first request verbatim; decisions, state, files touched and open questions; and the newest messages verbatim, within a budget sized to the target's context window.
   - "View handoff" shows exactly what is sent.
3. **The handoff is the default on every switch** (Settings can make full history the default, and each switch can pick the other).
   - **Same tool:** the chat continues in that tool's own session, with the handoff as context.
   - **Another tool:** a new chat starts on the target with the handoff, then the owner's message is sent.
   - **Switching back** to a tool the chat already used resumes that tool's session and passes only what was said since, so handoffs never stack.
4. **Low-quota warning:**
   - At 5% left (adjustable in Settings), a callout says a handoff is ready and offers to continue on the model with the most quota left.
   - A run that fails on a quota or rate limit gets the same callout, and continuing resends the failed message.
   - Local models have no quota and never warn. Paid APIs use the cost limit.
5. **One sidebar row per chat across switches:** a hub-side thread record links the chat's segments (tool, id, model, the message where each starts). The transcript shows a marker at each switch.
6. **Settings > Model switching (new section):**
   - "Carry a chat over as": Handoff (default) or Full history.
   - "Who writes the handoff": Local model (Ollama), else Haiku (default); Haiku; or the chat's own model.
   - "Local model for handoffs".
   - "Warn when quota is low": on, at 5%.
   - The fallback is always the model with the most quota left (owner).
7. **Scope:** everything above in one ticket (owner: "all of them").

**Rejected:**
- Always replaying the full transcript (it bloats the context, overflows smaller windows, and rereads everything at full price).
- Writing the handoff only when quota hits 5%: the remaining quota may not cover reading a long chat.
- A "start a new chat" button only (that isn't seamless).

## Changes
- Planned: `chats/threads.rs` (thread records, handover builder), `chats/runs.rs` (switch command, per-model history budget), `chats/handoff.rs` (background handoff writer), settings (Model switching section), `ChatView.tsx` (picker on open chats, divider, callout), `api.ts`, ARCHITECTURE.md.

## Verification
- Planned:
  - unit tests on the handover builder (budget, verbatim first request, no stacking on switch-back);
  - the real-app tests Plain↔Plain, Claude Code→Antigravity→back, and Claude Code→Plain;
  - a forced quota failure shows the callout;
  - `code-reviewer` and `qa-checker`.
