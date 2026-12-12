# T-046: Switch models in an open chat, with a context handover

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-11 · **Closed:** 2026-12-12
- **Renumbered:** first opened as T-043 (commit ed15765, PR #28); renumbered 2026-12-11 because PR #25 also uses T-043.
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

## Decision (owner, 2026-12-11; mockup v2 `../shots/T-046/swap-mockup-v2.png`)
An earlier draft continued same-tool switches with the full history. The owner pointed out that every switch rereads the whole chat anyway: prompt caches belong to one model, so the first message on the new model reads everything at full price, and on a local model it means reprocessing the whole chat. That led to the plan below.

1. **Picker in an open chat:** the new-chat model picker also appears in an open chat's composer. Every model can be picked, Claude Code to Claude Code included. Each model shows its quota left, and the menu shows what each way of carrying the chat over sends ("Handoff · 2.8k tokens", "Full history · 84k tokens").
2. **An always-ready handoff:**
   - After each reply, once the chat has grown enough, the hub updates the chat's handoff in the background, from the previous handoff plus the new messages.
   - It holds the first request verbatim; decisions, state, files touched and open questions; and the newest messages verbatim, within a budget sized to the target's context window.
   - "View handoff" shows exactly what is sent.
3. **The handoff is the default on every switch** (Settings can make full history the default, and each switch can pick the other).
   - **Handoff (any target, same tool included):** start a new session on the target, seeded with the handoff (a new segment).
   - **Full history:** if the target is the same tool and supports changing model on resume (`claude --resume <id> --model <alias>`, or Hub chats updating `source`/`model` on `HubChat`), resume that session with the new model; otherwise send the rendered transcript capped at the target's context budget.
   - **Switching back** to a `(tool, model, source)` an earlier segment used resumes that segment's session and prefixes `"Since you were last here:"` with only the messages since it was left (budgeted), so handoffs never stack.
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
- `src-tauri/src/store/model.rs`, `mod.rs`, `tests.rs`: added `SwitchCarry`, `HandoffWriter`, `QuotaWarnPct` (default 5%, 1..=99 or off), `handoff_local_model`, validation and tests.
- `src-tauri/src/chats/threads.rs`, `mod.rs`, `model.rs`, `claude.rs`, `agy_history.rs`, `hub.rs`, `backends.rs`: added `ThreadStore` (`chat-threads.json` atomic persistence + `.bad` quarantine + switch rollback), sidebar `fold_summaries`, stitched multi-segment transcripts with `Role::Switch` (`"Context reset"` on same-model resets) and stripped handoff wrappers, `Transcript::effort`, `SessionUsage` / `read_last_turn_usage`, `HubStore::set_model`, and `Backends::remove`.
- `src-tauri/src/chats/handoff.rs`, `providers/mod.rs`, `providers/ollama.rs`: added token/context-window budgeting (`min(window / 8, 4_000)` for lean handoffs), tight bullet-point `WRITER_SYSTEM_PROMPT`, deduplicated `render_handoff`, `render_switch_back`, `wrap_seeded_prompt`/`strip_seeded_prompt`, `should_refresh_handoff` (`> 1_600` chars or `>= 6` User/Assistant turns with `>= 600` chars), `find_recent_handoff_file` / `render_handoff_from_file` (scoped to project folder, replacing generated handoffs when a recent/mentioned `HANDOFF.md` exists), `/api/show` `model_context_length` parser, symmetric `:latest` matching in `same_model`, `loaded_models`, and single-worker `HandoffManager`.
- `src-tauri/src/chats/runs.rs`, `src-tauri/src/lib.rs`, `src-tauri/src/system.rs`, `src-tauri/src/providers/strata_runtime.rs`: added `get_chat_handoff`, `get_chat_context` (`ChatRuns::last_usage`, Claude Code last-turn JSONL usage + 1M window support), `refresh_chat_handoff`, `switch_chat_model` (switch-back, Hub-to-Hub Full, same-tool Full resume, Handoff/Reset/cross-tool new session), `is_quota_error`, background handoff scheduling, early `StrataUse` + `active_ollama_models`, `StrataRuntime::stop_other_hub_runs`, and `system::unload_other_local_models`.
- `src/settings/`: added `Model switching` settings fields and `SettingsView.tsx` section matching Mockup D.
- `src/ui/Meter.tsx`, `Badge.tsx`, `brain/design/COMPONENTS.md`: added `warnAt`/`dangerAt` threshold props on `Meter` and optional `className` on `Badge` for truncated paths.
- `src/chats/api.ts`, `quotaHelper.ts`, `liveRuns.ts`, `devMock.ts`, `src/system/`, `src/components/NewChatControls.tsx`, `ChatView.tsx`, `ChatContextCard.tsx`, `ThisComputerCard.tsx`, `App.tsx`, `src/ui/Menu.tsx`: extracted reusable `ModelMenu`, rendered `switch` dividers and `View handoff` dialog, added low-quota and quota-failure `Callout`, synced `This computer` card + auto-unload-before-reload, and added the right-hand `Context` card (`ChatContextCard`), composer `%` pill, and `ChatContextDialog` (`Reset with handoff`, `Compact chat`, `View handoff`).
- `brain/engineering/ARCHITECTURE.md`: documented `threads.rs`, `handoff.rs`, `runs.rs`, `ChatContextCard`, `HANDOFF.md` auto-replacement, and auto-unload flow.
- Merged via [PR #29](https://github.com/Oralino/Central-Hub/pull/29): `9edcbe5` (`feat: switch models with handoff, queued Strata send, chat tasks, and full-access mode (T-046, T-047, T-048, T-049)`), merge commit `2405f90`.

### Review fixes (2026-12-11, second review)
Three `code-reviewer` passes on the whole diff plus read-only probing of the running app found these; all fixed:
- `HANDOFF.md` freshness had no upper bound, so idle chats picked up a newer file written by another chat in the same folder (seen live). Now the file must be written within 5 min after the chat's own activity (`find_recent_handoff_file`).
- `ThreadStore::load` treated any read error as empty, so the next save could wipe `chat-threads.json`. Now only a missing file is empty; other errors retry, then make the store read-only. Corrupt files go to a timestamped `.bad`; saves `sync_all` before rename.
- Handoff summaries and `HANDOFF.md` content are redacted for credential-shaped words (`redact_secrets`, sharing `looks_like_secret` with the roster check). The Local writer keeps the owner's Haiku fallback.
- Unloading: the in-use set is re-read before each Ollama unload and includes switch targets and the handoff writer's model; keeping "Ollama" with no model unloads nothing. `stop_other_hub_runs` reports only runs that really stopped and errors if one is still stopping, so the UI doesn't load a second model beside it; `StrataUse::try_new` refuses a send while a hub Strata run is stopping.
- Smaller: capped `read_last_turn_usage` scan and one parse in `get_chat_context`; sidebar titles from threads only for multi-segment threads; rollback checks the committed segment; incremental handoffs cover dropped turns next time; writer spawn failure no longer blocks for the timeout; unreadable segments don't save misaligned handoffs.
- Frontend: history loads when a run ends any way; quota callout stays until the resend starts; Compact goes through the send guard; failed switches restore the chosen model and draft; a chat switched away from stays busy until its run ends; context handlers guarded by chat; tighter quota regex; mock sends persist.

### Live-test fixes (2026-12-11, owner's app stuck on unload)
- Stopping a Strata model that was still loading only marked it Stopping; the running Strata step (plan, setup or `runtime start`) wasn't interrupted, so "Unloading previous local model…" hung 20-30 s and then errored. `HubRun.cancel` now ends the step's whole process tree at once (`process::run_collect_cancellable`, `run_keeping_job_cancellable`); `fail()` then cleans up as before. Live: stopped in under a second, Ollama loaded right after, no orphan processes.
- The Context card showed 32k for a Strata model loaded at 64k: the window came only from the model's name. The size picked in the Load form is now recorded (`strata_runtime::loaded_context_tokens`). Live: 65.5k.
- Chats used the worker-only "Ollama context" setting (128000) as the window though Ollama runs the model at 64k; chats now use the model's own size. Live: 65.5k.

## Verification
- Rust (`src-tauri/`): `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` (300 passed, 0 failed, 5 ignored).
- Frontend: `npm run format`, `npm run typecheck`, `npm run lint`, `npm run format:check`, `npm run build` (all exited 0).
- Live Tauri dev app (CDP port 9223):
  - Settings › Model switching UI, persistence to `settings.json`, and reload (`real-d-settings.png`).
  - Hub Plain `llama3.1:8b` → `qwen38-27b-64k:latest` with Full history (same `HubChat` id, context recalled).
  - Ollama via Claude Code relay (`qwen38-27b-64k:latest`) → Antigravity `Gemini 4 Hydrogen` with Handoff (`PINEAPPLE-77` recalled, `Role::Switch` marker, `View handoff` dialog, `real-a-picker.png`, `real-b-switched.png`) → switch back to Ollama Claude Code (`9941` recalled, `"Since you were last here:"` catch-up with no stacked handoff).
  - Sidebar folding: switched multi-segment thread shows as 1 row in `Projects`.
  - Low-quota warning (`99%` on Gemini showing `48%` left, `resets at` local time, fallback `Claude Opus 5.5 · Antigravity · 50% left`, `real-c-callout.png`), local model never warns at `99%`, and real Claude 5-hour limit failure callout resending on Antigravity fallback.
  - Auto-unload-before-reload (`unload_other_local_models` keeping same `:latest`/untagged Ollama model loaded, unloading Ollama when switching via `This computer` Load switch to Strata or switching to cloud).
  - `HANDOFF.md` auto-replacement (`noora` › `remember the passcode: PINEAPPLE.` active segment reported `handoffFile: "handoff.md"` in `get_chat_context`).
  - Live `Context` card & composer `%` pill (`Continue Central Hub from the handoff`: `36%`, `364k/1.00M tok`, `Messages 6.6k`, `Tools & system 358k`, `Prompt cache hit 360k`, `Handoff brief 3.7k`, non-clipping `ChatContextDialog` footer, `real-e-context.png`).
- `code-reviewer` (`pro`) and `qa-checker` (`flash`) completed (plus follow-up `code-reviewer` (`pro`) runs on auto-unload and Context/`HANDOFF.md`); all verified findings fixed and re-verified.
- Second review (2026-12-11): after the fixes above, `cargo fmt`, clippy and `cargo test` (307 passed, 0 failed, 5 ignored); `typecheck`, `lint`, `format:check`, `build` all pass.
- Live in the Tauri app over CDP (2026-12-11): queued Strata send, Strata to Ollama switch (`../shots/T-046/real-f-strata-to-ollama.png`), card unload, mid-load switch (fixed), context sizes.
- Third review & hands-on checks (2026-12-12):
  - `code-reviewer` on `strata_runtime.rs`, `process.rs`, and `ollama.rs`: fixed `strata_runtime::load_steps` so a failed `stop_profile` when Stop arrives as `runtime start` finishes reports `"Strata didn't stop it: …"` as `Failed` (matching `fail()`) instead of `finish_stopped`.
  - Live Tauri dev app (`t034-probe`, CDP): `Reset with handoff` on Ollama `qwen38-27b-64k:latest` opened a fresh thread (`Context reset · Handoff, 19 tokens`) and recalled `ORBIT-7`; model switch with a fresh `HANDOFF.md` showed `HANDOFF.md` (`Used on reset`) in the Context card and carried `PROJECT_MARKER: DELTA-9` across `qwen38-27b-64k via Ollama → llama3.1-8b-64k via Ollama`. `Compact chat` skipped (disabled on local models by design; Claude Code 5h quota at 0%).
  - `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` (319 passed, 0 failed, 5 ignored); `npm run typecheck`, `lint`, `format:check`, `build` all exit 0.
