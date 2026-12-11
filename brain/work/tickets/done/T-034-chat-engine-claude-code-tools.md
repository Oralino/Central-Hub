# T-034: Chat engine "Claude Code tools" on local and API models

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-11 · **Closed:** 2026-12-11
- **GitHub Issue:** -

## Summary
A new chat with a Local · API model and the engine "Claude Code tools" runs Claude Code against that model. It can read, edit and run commands in the folder, under the chosen permission mode. The chat is a normal Claude Code session: its history, sidebar entry and Continue use the T-010/T-011 code. The sidebar tags it with the model ("· qwen38-27b-64k via Ollama"). Depends on T-033 (picker). Always-hard areas: agent process lifecycle, credentials, provider settings only in the worker's environment.

## Decision
- **One env builder:** `providers/claude_backend.rs` (`Backend`, `apply`), used by build-job workers (`RealLauncher::claude_command`, whose `Backend` is now a re-export) and by chats.
  - It strips `ANTHROPIC_API_KEY`, `ANTHROPIC_AUTH_TOKEN` and `ANTHROPIC_BASE_URL` from the child, then sets the backend's own variables.
  - Keys go only into that one child's environment, never into args, files, logs or UI state, and the owner's Claude Code settings are never touched.
  - `--max-budget-usd` (Anthropic API) stays with the caller: workers use the job limit, chats Settings > Job limits.
- **Model slots:** for Ollama and FreeLLMAPI, `ANTHROPIC_MODEL`, `ANTHROPIC_SMALL_FAST_MODEL` and the three `ANTHROPIC_DEFAULT_*_MODEL` are pinned to the chosen model, with `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1`. Otherwise Claude Code's side requests ask the local server for Claude models it doesn't have. Strata's slots come from `strata connect`.
- **Found in the real test, 1: the owner's Ollama mod.** The owner's Claude Code mod (Agent Progress Mod, `hooks/ollama/execution.ts`) catches every Messages request that names an Ollama model. With `/ollama` on it blocked ours ("Ollama could not be used"); with it off it would swap in Sonnet. The mod already leaves alone a session started by Ollama's own launcher. So the hub marks its Ollama children the same way `ollama launch claude` does: `CLAUDE_CODE_PROVIDER_MANAGED_BY_HOST=1` and `OLLAMA_HOST` equal to the base URL. The mod needs no change.
- **Found in the real test, 2: reasoning effort.** With no `--effort`, Claude Code sent its default, and the `qwen38-27b-64k` chat template raised "Unexpected reasoning effort" (Ollama 500). The template accepts only xhigh/medium/low. Ollama children now get `--effort medium` unless one is set, the level the common templates (qwen, gpt-oss) share. A per-model thinking picker for local models can come later.
- **Remembered per chat:** `chats/backends.rs` keeps `<app data>/chat-backends.json` (session id → source and model, no secrets), written atomically (temp file, then rename) when `Started` gives the new chat's id, before the index rescan. `plan_run` reads it on every Continue and adds `--model` plus the source's environment. A corrupt file starts empty.
- **Trust:** `start_chat` takes `source`/`engine` and checks them against a fresh `local_sources` (the model must be listed now, and the engine allowed). `valid_model` refuses ids that could be read as flags, also for stored ids on resume. Plain chat is still refused until T-035.
- **Sidebar tag:** `ChatIndex.via` (session id → "model via source") rather than a field on `ChatSummary`, so the 15 places that build summaries stay as they were. `api.listChats` copies the tags onto the chats (`withVia`).
- **Rejected:** writing `ANTHROPIC_BASE_URL` into Claude Code settings or a profile (it changes the owner's global tool config); changing the owner's mod (the launcher marker is the standard way to say Ollama is the provider).

## Changes
Branch `feat/T-033-local-api-picker`.
- Core: `src-tauri/src/providers/claude_backend.rs` (new, with tests), `src-tauri/src/providers/mod.rs`, `src-tauri/src/orchestrator/launchers.rs`, `src-tauri/src/chats/backends.rs` (new, with tests), `src-tauri/src/chats/mod.rs` (`ChatsState::new(roots, data_dir)`, `via`), `src-tauri/src/chats/model.rs`, `src-tauri/src/chats/runs.rs` (`valid_model`, `plan_new_local`, `plan_run` with a backend, `Launch`, `add_budget`, `current_local_sources`, tests), `src-tauri/src/chats/tests.rs`, `src-tauri/src/lib.rs`.
- UI: `src/chats/api.ts` (`via`, `withVia`, `startChat` source/engine), `src/chats/liveRuns.ts`, `src/chats/devMock.ts`, `src/chats/ProjectsTree.tsx` (tag), `src/components/ChatView.tsx`.
- PR [#19](https://github.com/Oralino/Central-Hub/pull/19), merged 2026-12-11 as `d8921c8`. Commits:
  - `9df8685` feat: run Claude Code chats on local and API models (T-034)

## Verification
- `cargo test`: 233 passed, including `claude_backend` (Ollama strips inherited keys, pins every slot, sets the launcher marker and `--effort medium`; an API key goes only into the env; a missing key fails), `backends` (round trip, corrupt file), `local_chats_check_source_model_and_engine` and `a_local_chat_resumes_on_the_same_model`. Typecheck and lint are clean.
- Real app (`tauri dev`, driven over the debug port), Ollama `qwen38-27b-64k`, a throwaway folder with NOTE.txt, Plan mode:
  - The chat started, and its id and "qwen38-27b-64k via Ollama" tag arrived within 5 s.
  - Run 1 was blocked by the mod, which led to the launcher marker. Run 2 (Continue) got Ollama's 500 on the effort, which led to `--effort medium`.
  - Run 3 got Ollama's 500 "System message must be at the beginning": Claude Code's request needs reshaping for Qwen's template, which env and flags can't do. The owner chose a shaping relay (T-040). Until then Ollama offers only Plain chat, with "Coming soon for Ollama models." in the Engine picker (`LocalSource.tools_note`).
- Not verified for real: Strata (no model served on this PC), FreeLLMAPI (no token saved for the hub), Anthropic API (no key saved). Their env comes from the same `apply` that build-job workers have used since T-012 to T-018, and from `strata connect` (Strata's own tested Claude Code setup). Check one when it's available.
- Free gateway review (gemini-3.6-flash): the answer was cut off, with no verified findings. `qa-checker`: all checks pass (formatting, secrets, attribution, leftovers, personal info, nothing stray staged).
- `code-reviewer`: no path for a key to reach args, logs, files or the UI, and no blocking bug. Fixed:
  - (1) a corrupt `chat-backends.json` is moved to `.bad` instead of being overwritten by the next save, and a failed save is retried once;
  - (3) model slots are pinned only for a non-empty model;
  - (6) `+` is allowed in model ids.
- Noted, not changed:
  - (4) Ollama build-job workers now also run at `--effort medium` (unless the roster sets one), with the launcher marker; the worker tests don't cover this.
  - (5) As for workers, the Anthropic API key in a child's environment can be read by the tools that child runs (its Bash tool, in the chat's folder). That's inherent to passing the key by environment; a later hardening could look at whether Claude Code scrubs it for its tools.
  - (2) Map entries are never pruned. A chat id that never got a session file stays as a few bytes. Pruning in `list()` could drop a brand-new chat before its file exists, so it's left alone.
  - (7) A chat started on Ollama before the gate still resumes on Ollama and hits the Qwen template error, until T-040.
- What the real test did verify: `start_chat` with a source, the backend map written when the id arrives, the sidebar tag, and Continue reapplying model and environment (runs 2 and 3 reached Ollama with the right model).
