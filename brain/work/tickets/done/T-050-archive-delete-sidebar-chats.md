# T-050: Archive and delete chats from the sidebar

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-12 · **Closed:** 2026-12-12
- **GitHub Issue:** -
- **PR:** #30 (`571b311`, merged `9df3e80`)

## Summary
The owner wants to archive or delete chats directly from the sidebar, and view/unarchive archived chats when needed.

## Decision
Owner decisions (2026-12-12):
1. **Archive across tools:** Archive in Central Hub (`chat-archives.json` in Hub data dir) **and** mark archived in source tools where supported:
   - **Claude Code / Claude Desktop:** when a matching `local_*.json` session metadata file exists, update `isArchived: true` (and `false` on unarchive) via atomic write + backup; always record in `chat-archives.json` so CLI-only sessions archive too.
   - **Antigravity:** update `conversations_fts` `archived = 1` (or `0` on unarchive) when writable, falling back gracefully to Hub-only `chat-archives.json` if the DB is locked or read-only.
   - **Hub / Codex:** tracked in `chat-archives.json`.
   - Unarchiving reverses both Hub and source-tool archive state where possible.
2. **Delete:**
   - **Hub & Claude Code:** permanently delete the Hub chat file (`hub-*.json`) or Claude Code session JSONL (and linked `ThreadStore` / `Backends` / `chat-archives.json` entries; for multi-segment threads, clearly list and handle every segment or active segment) after a confirmation `Dialog` naming the chat title, tool, and exact file path(s) to be removed.
   - **Antigravity & Codex:** no permanent Delete action (archive/hide only).
3. **Sidebar UI:**
   - Hover/focus `...` (`more` icon) menu button on each sidebar chat row, plus right-click context menu (`Archive`, and `Delete` in danger tone for Hub/Claude Code).
   - An **Archived** toggle (`archive` icon button in the `Projects` header with count) switching the sidebar list to archived chats with one-click **Unarchive** (`undo`) and row `...` menu.
   - Mockup: [mockup.html](../shots/T-050/mockup.html) · [mockup.png](../shots/T-050/mockup.png) (awaiting owner approval before implementation).

## Changes
- `src-tauri/src/chats/archives.rs` (new): `ArchiveStore` persisting `<data dir>/chat-archives.json` atomically (`sync_all` + rename, `.bad` quarantine, `read_only` guard).
- `src-tauri/src/chats/claude.rs`: added `scan_archived`, `find_session_path`, `forget`, `clear_archived_cache`, `delete_session_file` (canonicalized inside `projects/<enc>/<id>.jsonl`, symlink guard), and `set_session_archived` (atomic update of Claude Desktop `local_*.json` `isArchived` with preserved initial `.bak` backup).
- `src-tauri/src/chats/antigravity.rs`: added `scan_archived` (shared `read_db_mode` / `scan_mode`) and `set_conversation_archived` (one-time `.vscdb.bak` snapshot via `VACUUM INTO`, `Result` error reporting on locked/read-only DBs).
- `src-tauri/src/chats/hub.rs`, `threads.rs`, `runs.rs`, `model.rs`, `mod.rs`, `src-tauri/src/lib.rs`: added `HubStore::file_path` / `delete`, `ThreadStore::thread_segments` / `remove_thread_for` / `is_read_only`, `ChatRuns::is_chat_running`, `ChatIndex::archived_count`, and Tauri commands `list_archived_chats`, `archive_chat`, `unarchive_chat`, `preview_delete_chat`, `delete_chat`.
- `src/chats/api.ts`, `devMock.ts`, `ProjectsTree.tsx`, `src/components/Sidebar.tsx`, `src/App.tsx`: added hover/focus `···` & right-click context menu on chat rows (`Archive`, plus `Delete` for Hub/Claude Code), Delete confirmation `Dialog` listing exact file path(s) with `Cancel` auto-focused, `Archived` sidebar toggle & view (`Unarchive` + `···` menu), and active chat clearing when archived or deleted.

### Review fixes (2026-12-12)
`code-reviewer` reviewed the full T-050 diff; fixed all 5 confirmed issues plus `data-autofocus` on `Cancel`:
- `ChatsState::transcript` and `stitched_transcript` now use `self.claude_path(...)` so archived Claude Code chats can still be opened.
- `ProjectsTree` `archivedCount` uses `index.archivedCount` whenever returning to Active so unarchiving everything then archiving again still shows the Archived button.
- `set_conversation_archived` now takes a one-time `.vscdb.bak` via `VACUUM INTO`, returns `Result` on locked/read-only DBs, `unarchive` preserves the `ArchiveStore` key if a source-tool write fails, `delete_chat` avoids writing to Antigravity's DB in mixed threads, and `ProjectsTree` surfaces `ArchiveResult.note`.
- `set_session_archived` preserves the original `.bak` (`if !bak.exists()`); `delete_session_file` rejects symlinks on both the file and parent folder (`symlink_metadata`).
- `delete_chat` refuses upfront if `ArchiveStore` or `ThreadStore` is `read_only`.

## Verification
- Rust (`src-tauri/`): `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` (**323 passed, 0 failed, 5 ignored**).
- Frontend: `npm run format`, `npm run typecheck`, `npm run lint`, `npm run format:check`, `npm run build` (all exit `0`).
- Live in the Tauri dev app (`t034-probe`, CDP port 9223):
  - Right-click & `···` menu on Hub chat showed `Archive` + `Delete` (`../shots/T-050/live-row-menu.png`); Antigravity chat showed `Archive` (`No delete`) with no `Delete`.
  - Archived the throwaway Hub chat (`archivedCount` `76 → 77`), opened `Archived · 77` (`../shots/T-050/live-archived.png`), clicked `Unarchive` (`77 → 76`, returned to Active).
  - Opened Delete confirmation `Dialog` (`Cancel` auto-focused, exact `.json` path shown, `../shots/T-050/live-delete-dialog.png`), confirmed `Delete chat`, and verified the `.json` file was deleted from disk and the row disappeared with zero console errors.
