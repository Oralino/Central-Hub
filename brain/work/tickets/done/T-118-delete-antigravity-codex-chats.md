# T-118: Delete Antigravity and Codex chats

- **Type:** change
- **Status:** done
- **Opened:** 2026-12-15 · **Closed:** 2026-12-15
- **GitHub Issue:** -

## Summary
Only Hub and Claude Code chats could be deleted from the sidebar; Antigravity and Codex rows showed "No delete" (T-050 limited them to archive). The owner wants Delete for them too.

## Decision
Delete the tool's own chat files after the same confirmation dialog: Antigravity `<id>.db` (CLI and app copies, with any `-wal`/`-shm` listed first), Codex `rollout-*-<id>.jsonl`. `delete_chat_file` refuses symlinks, a symlinked folder, the wrong extension and paths outside the folder taken from the configured roots. If a file is locked the rest is still removed, the error says to close the tool and retry, and a retry finishes the job. Claude.ai chats stay archive-only. Not removed: Antigravity's `brain/<id>` task logs and Codex's `archived_sessions` (left alone on purpose).

## Changes
- `src-tauri/src/chats/mod.rs`: `preview_delete`, `delete_chat`, new `agy_conversation_files`, `delete_chat_file`.
- `src-tauri/src/chats/tests.rs`: updated delete test, new `delete_chat_file_checks_folder_and_extension`.
- `src/chats/ProjectsTree.tsx`, `src/chats/devMock.ts`: Delete shown for the two tools.
- Branch `feat/T-118-delete-agy-codex-chats`.

## Verification
- Dev app (`dev:debug`): Delete appears in the menu of Antigravity and Codex rows; Antigravity dialog shows the exact `.db` path (cancelled, no real chat deleted). With fake-id files via `inv`: preview lists wal/shm/db in order; delete removes them; Claude.ai and an invalid id (`../x`) are refused; with the app copy locked, the other files were removed, the error asked to retry, and the retry cleaned up.
- `code-reviewer`: 4 findings fixed (meaningless folder check, preview missing wal/shm, sidecar checks and order, partial-failure message). Re-tested above.
- `cargo clippy -D warnings`, `cargo fmt`, 169 chats tests, `npm run typecheck`: pass. QA-checker skipped by the owner (CI runs the same checks).
- Not tested: light theme, narrow window, a real Codex file in the UI.
