# T-049: Full access permission mode in chats

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-12 · **Closed:** 2026-12-12
- **GitHub Issue:** -

## Summary
Allow the user to opt into `Full access` (unrestricted file edits and shell commands) directly from the chat composer's permission picker for both Antigravity and Claude Code (including local models on the Claude Code engine).

## Decision
The Rust backend already implements `PermissionMode::FullAccess` (`--dangerously-skip-permissions` in `providers/antigravity.rs`, `--permission-mode bypassPermissions` in `providers/claude_cli.rs`), previously wired only to the Settings opt-in for build-job workers. Exposed `"fullAccess"` as **"Full access"** (`"Edits and runs any command without asking"`) in `PermissionPicker`, separated below the safer modes with `MenuSeparator`, while keeping `"acceptEdits"` (`Accept edits`) as the default for new and existing chats.

## Changes
- `src/chats/api.ts`: added `"fullAccess"` to `PermissionMode`.
- `src/chats/liveRuns.ts`: accepted `"fullAccess"` in `savedMode` while keeping `"acceptEdits"` as the default.
- `src/components/ChatView.tsx`: added `"fullAccess"` to `MODES` and rendered `MenuSeparator` before it in `PermissionPicker`.
- `src-tauri/src/providers/mod.rs`: updated `PermissionMode::FullAccess` doc comment.
- Merged via [PR #29](https://github.com/Oralino/Central-Hub/pull/29): `9edcbe5` (`feat: switch models with handoff, queued Strata send, chat tasks, and full-access mode (T-046, T-047, T-048, T-049)`), merge commit `2405f90`.

## Verification
- Frontend: `npm run typecheck`, `npm run lint`, `npm run format:check`, `npm run build` (all exit 0).
- Rust (`src-tauri/`): `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` (319 passed, 0 failed, 5 ignored).
- Live Tauri dev app (`t034-probe`, CDP port 9223):
  - `PermissionPicker` renders **Full access** (`"Edits and runs any command without asking"`) below a separator (`../shots/T-049/permission-picker.png`).
  - New chats still default to **Accept edits**; selecting **Full access** persists `"fullAccess"` per chat in `hub.chatPermission`.
  - **Antigravity** (`gemini-4-neon`, `--dangerously-skip-permissions`): executed `Bash` (`cmd /c echo %COMPUTERNAME%` → `DESKTOP-OPQVSV4`) with no refusal and zero console errors.
  - **Claude Code** engine via local **Ollama** (`qwen38-27b-64k:latest`, `--permission-mode bypassPermissions`): executed `Bash` (`hostname` → `DESKTOP-OPQVSV4`) with `permissionDecision: {"decision":"accept","source":"config","reasonType":"mode"}`, no refusal, and zero console errors.
