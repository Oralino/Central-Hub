# T-011: Start new Claude Code and Antigravity chats from the hub

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-10 · **Closed:** 2026-12-10
- **GitHub Issue:** -

## Summary
Make "New chat" work: the owner picks a model (grouped "Claude Code · plan" and "Antigravity · quota"), a thinking level, a permission mode and a folder, then sends the first message. The hub starts a new chat in that tool, opens it, and lists it in the sidebar; from then on it is an ordinary chat that can be continued in the hub (T-010) or in the tool. Mockup approved by the owner on 2026-12-10 (`t011_new_hub_chat_mockup`).

## Decision
- The tool's own CLI starts the chat, the same way T-010 continues one, minus the resume flag: `claude -p --model <alias> --effort <level> ...` and `agy --model=<id> ...` with the prompt on stdin. The chat is then the tool's own, saved where it saves its chats.
- The new chat's id comes from the stream's first line (`system/init.session_id`, agy `init.conversation_id`), carried in `ProviderEvent::Started`. Until it arrives the UI keeps the reply under a temporary `new:N` key, and `ChatView` switches to the adopted chat only if the owner is still viewing that `new:N` run.
- When a new chat's reply ends, `launch` rescans the index before sending the final event (or waits for child exit and rescans again if the session isn't indexed yet), so the history reload and the sidebar both find the chat. `ChatView` gates `waitingForNew` on `live.doneCount === 0` so stopping or failing a new chat keeps its end line visible.
- `launch` registers the run without holding the `runs` mutex across `process::start` or PATH scans, records `Run.chat_id` on `Started`, and handles early `cancel_chat_run` requests via `cancel_requested`.
- Models: Claude Code uses the CLI's aliases (fable, opus, sonnet, haiku), which always mean the latest model; Antigravity's list comes from `agy models`, cached after the first successful read, with thinking levels taken from the model-name suffix (Low, Medium, High, XHigh). Transient `agy models` errors are not cached so reopening the menu retries, and `null` effort is preserved across remounts for zero-effort models.
- The folder comes from the UI (the owner picks it via top-8 project folders or `tauri-plugin-dialog`), so the core checks it is an existing absolute folder; model ids are checked against the catalog so they can't be read as flags.
- Idle RAM target raised from 90 MB to 200 MB (owner decision, 2026-12-10) after eager model loading measured 87.1–90.9 MB.
- Not in this ticket: the orchestrator starting build jobs from chat (item 4), Ollama, Strata and API models.

## Changes
Branch `feat/T-011-new-chats`.
- Core: `src-tauri/src/providers/mod.rs` (`Started.session_id`, `Effort`), `src-tauri/src/providers/claude_cli.rs` (`new_command`), `src-tauri/src/providers/antigravity.rs` (`new_command`, `ModelFamily`, `parse_models`), `src-tauri/src/providers/mock.rs`, `src-tauri/src/chats/runs.rs` (`list_models`, `start_chat`, `plan_new`, non-blocking `launch`, async `cancel_chat_run`, exit-fallback rescan), `src-tauri/src/lib.rs`, `src-tauri/capabilities/default.json` (`dialog:allow-open`), `src-tauri/Cargo.toml` & `Cargo.lock` (`tauri-plugin-dialog`).
- UI: `src/components/NewChatControls.tsx` (model/thinking/folder pickers, `hub.newChat` storage, accessibility and menu alignment fixes), `src/components/ChatView.tsx`, `src/chats/liveRuns.ts` (`startNewChat`, `adopt`, `onNewChat(oldKey, chat)`), `src/chats/ProjectsTree.tsx` (`chats-changed`), `src/chats/api.ts`, `src/chats/devMock.ts`, `src/App.tsx`, `package.json` & `package-lock.json`.
- Docs: `CLAUDE.md`, `brain/product/REQUIREMENTS.md`, `brain/engineering/ARCHITECTURE.md`, `brain/engineering/WALKTHROUGH.md` ("Starting a chat from the hub (T-011)"), `brain/design/DESIGN.md` ("New chat (T-011)"), `TASKS.md`, `DONE.md`.
- Commits:
  - `eecfc30` feat: start new Claude Code and Antigravity chats from the hub (T-011)
  - `9a70ee7` fix: address T-011 review findings in new-chat lifecycle and pickers (T-011)
  - this closing docs commit

## Verification
- After review fixes (`9a70ee7`): `npm run typecheck` and `npm run build` passed; `cargo fmt --check` and `cargo clippy --all-targets -- -D warnings` passed; `cargo test` (outside sandbox) passed all 83 tests (0 failed, 3 `#[ignore]`d); inside sandbox 80 passed and only the 3 known sandbox-restricted untouched tests failed.
- Pre-fix (`eecfc30`) end-to-end verification: dev UI with mock; packaged release app driven over CDP (`WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port`) tested a new Claude Code chat (Haiku, Low, Plan only) streaming, history reload, and follow-up reply, plus a new Antigravity chat (Gemini 4 Neon, Low), with no `claude`/`node`/`bun`/`agy` processes left; idle RAM measured 87.1, 87.2, 87.5, and 90.9 MB (owner raised limit to 200 MB).
- Review & QA: `code-reviewer` identified 4 High, 3 Med, and 1 Low findings (all fixed in `9a70ee7`); `qa-checker` confirmed clean secret, AI attribution, hardcoded-path, debug-leftover, and `aria-label` checks.
