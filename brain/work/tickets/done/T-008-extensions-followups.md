# T-008: Extensions tab follow-ups: lasting Undo, skill/agent off switch, backups list

- **Type:** feature
- **Status:** done
- **Opened:** 2026-12-09 · **Closed:** 2026-12-09
- **GitHub Issue:** -

## Summary
Owner request (2026-12-09), after T-005 shipped with these limits:
- Undo is lost when the hub restarts.
- Skills and agents have no off switch.
- Backups can only be restored by hand.

The owner asked for all three: keep Undo across restarts, an off switch for skills and agents, and a Backups list with Restore. A running Claude Code session only reads `~/.claude.json` at start; the hub can't change that, and the preview already says so.

## Decision
The owner approved the Backups dialog and skill/agent off-switch mockups and chose `.hub-disabled` beside the item (2026-12-09), after weighing it against the hub's app data folder.
- **Lasting Undo:** records (paths, an FNV-1a fingerprint, a label; no contents or secrets) are saved in `<app data>/undo.json`, newest 100. They are checked against the managed files and folders when used, and dropped once used. A corrupt file is kept as `undo.json.bad`.
- **Off switch:** a same-drive rename into `.hub-disabled` (`moves.rs`). It never overwrites: files move by hard link and then the original is deleted. Linked folders on another drive get a clear error. Skills inside plugins and claude.ai synced skills stay read-only.
- **Backups dialog:** Restore splices back only the keys the hub manages, so `~/.claude.json` keeps Claude Code's own state. Plugin-registry backups aren't restorable. Rejected: a whole-file restore (it would roll back unrelated state).

## Changes
- Branch `feat/T-008-extensions-followups`.
- Core: `src-tauri/src/extensions/` `moves.rs` and `backups.rs` (new); `writer.rs`, `mod.rs`, `scan.rs`, `model.rs`, `roots.rs`, `jsonfile.rs` and `tests.rs` changed; `lib.rs` registers `list_backups`.
- UI: `src/extensions/BackupsDialog.tsx` (new); `ExtensionsView.tsx`, `PreviewDialog.tsx`, `api.ts` and `devMock.ts` changed.
- Docs: ARCHITECTURE.md, WALKTHROUGH.md, DESIGN.md.

## Verification
- `cargo test`: 41 passed. New tests cover skill and agent off/on and undo, never overwriting, undo across a restart, the backups list with labels and undoable state, restore keeping Claude Code's own keys, bad restore ids, used undo records, a tampered or corrupt `undo.json`, and file moves never replacing.
- Clippy (`-D warnings`), fmt, `npm run typecheck` and `npm run build`: clean. QA found no secrets or leftovers.
- The Backups dialog was checked in the browser with the dev mock.
- The T-005 packaged app was checked against the real configs on this PC through WebView2's debug port (101 extensions; the edit form showed masked values only). No real config was written.
- `code-reviewer`: 8 findings. Fixed: file overwrite race, cross-drive message, corrupt `undo.json`, undo path checks, plugin-registry restore, used undo records. Already handled: duplicate names get unique ids. Left: caching fingerprints in the Backups list (performance only).
